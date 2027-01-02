// play.rs
// Spell casting, land plays, and activated abilities.
//
// Casting is a staged pipeline driven by `PendingChoice`:
//   free cast -> X (if any) -> optional and hybrid costs -> modes -> targets
//   per clause -> payment.
// Activations announce X, hybrid choices, modes and targets, then pay. Both
// pipelines end in `PendingChoice::Pay`; every cost, crew and waterbend
// included, is a component of that payment (`flow/payment.rs`).
// Activations name an `ActivationSource`: a permanent, or a card whose
// ability functions from its owner's hand or graveyard (cycling, "return
// this card from your graveyard").

use super::history_reads::{HistoryMask, PlayerHistoryFact};
use crate::flow::spell_program::{bind_spell, candidate_clauses};
use crate::state::ability::{AbilityKey, AbilitySet};
use crate::state::card::{
    mana_output_min_spell_mana_value, EntryScope, ManaPaymentAssist, ReplacementEffect,
    TriggeredManaOutput,
};
use crate::state::stack_object::AdditionalCostKind;
use crate::state::stack_object::TargetAnswers;
use std::{borrow::Cow, collections::HashSet, ops::RangeInclusive, sync::Arc};

use crate::compiler::{self, FactMask};
use crate::state::bound_program::{BoundProgram, CastConditions, ClauseId};
use crate::{
    agent::action::{Action, AgentError},
    cards::tokens::public_activation,
    flow::{
        cast_permission::{PlayGrant, PlayPermission, PlayRoute},
        decision::{CastOffer, Frame, ResolutionTarget, RootCompletion},
        event::GameEvent,
        game::{
            ActivatedTargeting, ActivationSource, CastAlternative, CastChoiceStep, CastChoices,
            CastOrigin, DivisionParent, Game, HarmonizeTap, HybridAnnouncement, OfferedMana,
            PendingChoice, SpellTargeting,
        },
        knowledge::Announcement,
        mana::{PaymentModel, TeamworkSources},
        modes::ModeSelection,
        payment::{
            CostComponent, CostPermissionContext, GraveyardExile, GraveyardExileNeed, Help,
            HelpSource, Operation, Payment, TappedReturn, FORAGE_CARDS, FORAGE_FOOD,
        },
        proposed_event::{EntryFace, EventBinding, LibraryDeparture, ZoneEntry},
        statics::{Asker, BoardFeature, CastProhibition, PlayerPlayRules},
        trigger::ExileLink,
        turn::StepKind,
    },
    state::{
        ability::{
            Effect, EffectValue, Modes, PaymentCost, Program, TargetClauses, TargetRequirement,
        },
        card::{
            ActivatedAbilityDefinition, ActivationZone, AdditionalCost, AlternativeCost, CardType,
            EffectiveActivation, Keyword, PrintedCharacteristics, SpellProfile, StaticAbility,
        },
        effect::{CopyException, Modification, PlayerEffectRecord, SpellCostRecord},
        game_object::{
            AbilitySource, CardId, Object, ObjectId, PermanentId, PlayerId, Target, Timestamp,
        },
        mana::{Color, ManaCost, ManaSpending, SpellSnapshot, SpendingContext, SpendingObject},
        payment::{How, PaymentReceipt, Toward},
        permanent::{ActivationLimits, CounterKind, Permanent},
        permission::{
            LeaveStack, PlayCost, PlayFace, PlayKeyword, PlayLimit, PlayScope, PlayTerms,
        },
        predicate::CardPredicate,
        stack_object::{ActivatedAbilityOnStack, AnnouncedCost, CostGrant, SpellOnStack},
        zone::ZoneType,
    },
};

fn single_mode_pending(rule: &Modes, chosen: &[usize]) -> bool {
    chosen.is_empty()
        && rule.up_to.is_none()
        && rule.when_kicked.is_none()
        && rule.pawprint_budget.is_none()
}

/// A mode's place in [`CastChoices::priced_modes`].
fn mode_bit(mode: usize) -> u8 {
    1 << mode
}

/// Another alternative cost may still be chosen (CR 118.9a). Replacing a
/// printed X fixes it at zero, so a cast with X announced cannot switch.
fn permits_alternative_cost(cast: &CastChoices, spell: &PrintedCharacteristics) -> bool {
    cast.alternative.is_none()
        && !(cast.x > 0 && spell.mana_cost.as_ref().is_some_and(|cost| cost.x > 0))
}

enum SettledChoice {
    Fixed(CastChoices),
    /// Ask the caster about `step`.
    Ask {
        cast: CastChoices,
        step: CastChoiceStep,
    },
}

/// One instance of casualty on a spell being cast (CR 702.153a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CasualtyInstance {
    pub grant: CostGrant,
    pub power: u8,
}

impl CasualtyInstance {
    pub(crate) fn cost(self) -> crate::state::card::SacrificeCost {
        crate::state::card::SacrificeCost {
            count: 1,
            predicate: CardPredicate::card_type(CardType::Creature)
                .with(|fields| fields.min_power = Some(i32::from(self.power))),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        }
    }
}

/// The cost a pending cast cost choice asks about.
pub(crate) enum CastCostPrompt<'a> {
    Alternative(usize, AlternativeCost),
    Additional(usize, usize, &'a AdditionalCost),
    Casualty(usize, CasualtyInstance),
    Conspire(usize, CostGrant),
}

impl CastCostPrompt<'_> {
    pub(crate) fn answer(
        &self,
        cast: &CastChoices,
        pay: bool,
    ) -> Result<(CastChoices, CastChoiceStep), AgentError> {
        let (answered, next) = match *self {
            Self::Alternative(index, ref cost) => {
                let (answered, next) = cast.clone().answer_alternative(index, pay)?;
                return Ok((answered.replacing_x(pay, cost), next));
            }
            Self::Additional(index, slot, cost) => (
                if pay {
                    cast.with_additional((slot, cost))
                } else {
                    cast.clone()
                },
                CastChoiceStep::Additional(index + 1),
            ),
            Self::Casualty(index, instance) => (
                if pay {
                    cast.with_grant(AnnouncedCost::Casualty(instance.grant))
                } else {
                    cast.clone()
                },
                CastChoiceStep::Casualty(index + 1),
            ),
            Self::Conspire(index, grant) => (
                if pay {
                    cast.with_grant(AnnouncedCost::Conspire(grant))
                } else {
                    cast.clone()
                },
                CastChoiceStep::Conspire(index + 1),
            ),
        };
        Ok((answered, next))
    }
}

/// The parts of one offered cast that an unlimited permission can change.
/// Include any non-mana part of a new `PlayCost` variant in this signature.
#[derive(PartialEq, Eq)]
struct RouteCast {
    price: CastPrice,
    instant_timing: bool,
    alternative_cost: bool,
    flash_surcharge: bool,
}

/// The terms fixed by a priority offer before X, optional costs, or targets.
/// Route comparison omits costs common to the printing.
#[derive(PartialEq, Eq)]
pub(crate) struct CastPrice {
    pub mana: Option<ManaCost>,
    /// Includes nonmana text-swap costs (CR 118.9) alongside additional costs.
    pub additional: Vec<crate::state::ability::PaymentCost>,
    pub spending: Option<ManaSpending>,
    pub waterbend: bool,
    pub leave_stack: LeaveStack,
    pub enters_with: Option<CounterKind>,
    pub warped: bool,
    pub cost_increase: Option<ManaCost>,
    /// Casting keywords can change what happens after paying an equal price
    /// (CR 702.138b, 702.180a).
    pub keyword: Option<PlayKeyword>,
    pub flash_cleanup_sacrifice: bool,
}

/// Equal prefixes price alike even when different pip choices produced them.
pub(super) fn find_payable_hybrid(
    cost: &ManaCost,
    announce_pairs: bool,
    prefix: HybridAnnouncement,
    visited: &mut HashSet<HybridAnnouncement>,
    payable: &impl Fn(ManaCost) -> Option<ManaCost>,
) -> Option<ManaCost> {
    if !visited.insert(prefix) {
        return None;
    }
    if let Some(options) = cost.hybrid_options(prefix.count(), announce_pairs) {
        return options.into_iter().find_map(|side| {
            find_payable_hybrid(cost, announce_pairs, prefix.choose(side), visited, payable)
        });
    }
    payable(
        cost.clone()
            .with_announced_hybrid(prefix.count(), prefix.mana, announce_pairs),
    )
}

/// CR 707.9b acquires the ability as written. Its new source supplies the
/// grant identity and spending context when the copy is activated, and the
/// copying effect records the set it stays linked to (CR 607.5).
fn copiable_activation(ability: &ActivatedAbilityDefinition) -> Arc<CopyException> {
    Arc::new(CopyException::GrantActivated(Box::new(public_activation(
        ability,
    ))))
}

impl SpellTargeting {
    fn write_choices_to(self, spell: &mut SpellOnStack, sneaked: bool) -> CastChoices {
        if sneaked {
            spell.spent.cast_with(PlayKeyword::Sneak);
        }
        spell.x = self.cast.x;
        spell.announced_costs = self.cast.announced_costs.clone();
        spell.gift_recipient = spell.announced_costs.gift_recipient(spell.controller);
        spell.bound = self.bound;
        spell.answers = self.targets.answers;
        self.cast
    }
}

impl CastChoices {
    /// The printed spell being cast. Once announced, the card on the stack
    /// already shows that face (CR 601.2a, 712.8b).
    pub(crate) fn spell<'a>(&self, object: &'a Object) -> &'a Arc<PrintedCharacteristics> {
        let profile = if self.origin.is_some() {
            SpellProfile::Front
        } else {
            self.profile
        };
        crate::cards::content_pack::spell_face(object, profile).expect("offered spell profile")
    }

    /// The chosen spell's mana value, including X. A transforming back face
    /// cast with disturb uses its front face's cost (CR 712.6b).
    pub(crate) fn mana_value(&self, card: &Object, face: &PrintedCharacteristics) -> u8 {
        match self.profile {
            SpellProfile::Front => card.mana_value_with_x(self.x),
            SpellProfile::BackFace if !card.modal_back => card.mana_value_with_x(self.x),
            _ => face
                .mana_cost
                .as_ref()
                .map_or(0, |cost| cost.mana_value_at(self.x)),
        }
    }

    /// Select the spell face and, for changed or face-down text, the
    /// alternative cost that comes with it (CR 702.37c, 702.96a, 702.148a). `None` when the cast already took another alternative.
    pub(crate) fn with_profile(self, profile: SpellProfile) -> Option<Self> {
        let cast = Self { profile, ..self };
        match Self::profile_alternative(profile) {
            Some(cost) => cast.choose_alternative(cost),
            None => Some(cast),
        }
    }

    fn profile_alternative(profile: SpellProfile) -> Option<CastAlternative> {
        match profile {
            SpellProfile::Swapped(keyword) => Some(CastAlternative::TextSwap(keyword)),
            SpellProfile::FaceDown => Some(CastAlternative::FaceDown),
            _ => None,
        }
    }

    /// The only writer of `alternative`: `None` when one is already chosen,
    /// since a spell takes at most one alternative cost (CR 118.9a).
    pub(crate) fn choose_alternative(self, alternative: CastAlternative) -> Option<Self> {
        self.alternative.is_none().then_some(Self {
            alternative: Some(alternative),
            ..self
        })
    }

    /// CR 107.3b: an alternative cost without {X} replaces the printed X, so
    /// X is zero once it is taken.
    fn replacing_x(self, taken: bool, cost: &AlternativeCost) -> Self {
        if taken && !cost.announces_x() {
            Self { x: 0, ..self }
        } else {
            self
        }
    }

    /// Replacing the printed mana cost fixes its X at zero (CR 107.3b).
    /// `None` when the spell already takes another alternative cost.
    pub(crate) fn without_mana_cost(self) -> Option<Self> {
        Self { x: 0, ..self }.choose_alternative(CastAlternative::Free)
    }

    /// Apply the answer to the alternative cost at `index`. Taking it
    /// settles alternatives (CR 118.9a); declining offers the next one
    /// (CR 601.2b). A second alternative is an error, never a silent no-op.
    fn answer_alternative(
        self,
        index: usize,
        pay: bool,
    ) -> Result<(Self, CastChoiceStep), AgentError> {
        if !pay {
            return Ok((self, CastChoiceStep::Alternative(index + 1)));
        }
        let cast = self
            .choose_alternative(CastAlternative::Cost(index))
            .ok_or_else(|| AgentError("an alternative cost is already chosen".into()))?;
        Ok((cast, CastChoiceStep::Additional(0)))
    }

    fn with_grant(&self, cost: AnnouncedCost) -> Self {
        let mut answered = self.clone();
        answered.announced_costs.record(cost);
        answered
    }

    fn additional_open(&self, (slot, cost): (usize, &AdditionalCost)) -> bool {
        !self.announced_costs.has_printed_slot(slot)
            && !(self.resolving && matches!(cost, AdditionalCost::FlashSurcharge(_)))
    }

    fn with_additional(&self, (slot, cost): (usize, &AdditionalCost)) -> Self {
        let mut answered = self.clone();
        answered.announced_costs.record_additional(slot, cost, 1);
        answered
    }

    pub(super) fn matches_spell(
        &self,
        game: &Game,
        object: ObjectId,
        predicate: &CardPredicate,
        asker: Asker<'_>,
    ) -> bool {
        // Once announced, the stack object already shows the chosen face (CR 601.2a).
        if self.profile.is_front()
            || self.origin.is_some()
            || game.state.zones.zone_of(object) == Some(ZoneType::Stack)
        {
            return game.object_matches_predicate(object, predicate, asker);
        }
        let card = &game.state[object];
        let spell = self.spell(card);
        game.with_predicate_source(asker, predicate, |source| {
            predicate.matches(
                &crate::state::predicate::PrintedTarget {
                    candidate: Some(object),
                    added_colors: game.global_added_colors(),
                    added_subtypes: &game.spell_creature_types(object, None),
                    face_down: self.profile == SpellProfile::FaceDown,
                    ..crate::state::predicate::PrintedTarget::new(spell, card.kind())
                },
                source.as_ref(),
            )
        })
    }

    fn prohibited_by(
        &self,
        game: &Game,
        object: ObjectId,
        prohibitions: &[CastProhibition],
    ) -> bool {
        let card = &game.state[object];
        let face = self.spell(card);
        let mana_value = self.mana_value(card, face);
        prohibitions.iter().any(|prohibition| {
            if let (Some((condition, controller)), Some(source)) =
                (&prohibition.when, prohibition.source)
            {
                if !game.check_source_condition(condition, *controller, source) {
                    return false;
                }
            }
            if let Some(last_allowed) = usize::from(prohibition.each_turn).checked_sub(1) {
                let asker = prohibition.source.map_or(Asker::Rules, Asker::Source);
                let casts = &game.state.turn.casts.this_turn[prohibition.player.0];
                let mut already = casts.iter().filter(|&&cast| {
                    game.recorded_cast_matches_predicate(cast, &prohibition.spells, asker)
                });
                if already.nth(last_allowed).is_none() {
                    return false;
                }
            }
            game.with_predicate_source(
                prohibition.source.map_or(Asker::Rules, Asker::Source),
                &prohibition.spells,
                |source| {
                    prohibition.spells.matches(
                        &crate::state::predicate::PrintedTarget {
                            candidate: Some(object),
                            mana_value,
                            added_colors: game.global_added_colors(),
                            added_subtypes: &game
                                .spell_creature_types(object, Some(prohibition.player)),
                            ..crate::state::predicate::PrintedTarget::new(face, card.kind())
                        },
                        source.as_ref(),
                    )
                },
            )
        })
    }
}

impl CastOffer {
    /// The resolving instruction supplies timing, so no flash surcharge is due (CR 608.2g).
    pub(crate) fn cast_choices(
        &self,
        object: &Object,
        profile: SpellProfile,
    ) -> Option<CastChoices> {
        let spell = crate::cards::content_pack::spell_face(object, profile)?;
        // A free cast already has an alternative cost and take changed text (CR 118.9a).
        let cast = CastChoices::default().with_profile(profile)?;
        let cast = match &self.cost {
            PlayCost::Normal | PlayCost::OwnManaCost => cast,
            PlayCost::WithoutPayingManaCost => cast.choose_alternative(CastAlternative::Free)?,
            PlayCost::Mana(cost) | PlayCost::Miracle(cost) => {
                cast.choose_alternative(CastAlternative::Mana(OfferedMana::new(cost)?))?
            }
            PlayCost::PayCountersManaValue(kind) => {
                cast.choose_alternative(CastAlternative::PayCountersManaValue(*kind))?
            }
            PlayCost::Discard => cast.choose_alternative(CastAlternative::Discard)?,
            // These price a play permission; no resolving instruction states them.
            PlayCost::Sneak(_)
            | PlayCost::BeamMeUp(_)
            | PlayCost::GrantedBeamMeUp
            | PlayCost::WaterbendManaValue
            | PlayCost::Foretell
            | PlayCost::PayLifeManaValue => return None,
        };
        Some(CastChoices {
            spending: self.spending,
            resolving: true,
            window_keyword: self.keyword,
            leave_stack: if self.leave_stack == LeaveStack::ExileInsteadOfGraveyard
                && !spell.types.is_instant_or_sorcery()
            {
                LeaveStack::Normal
            } else {
                self.leave_stack
            },
            ..cast
        })
    }
}

/// The generic mana a creature's tap takes off a harmonize cost: its power,
/// negative power counting as zero (CR 702.180a, 107.1b).
fn harmonize_power(creature: &crate::flow::statics::Characteristics) -> u8 {
    u8::try_from(creature.power.max(0)).unwrap_or(u8::MAX)
}

/// A creature that may be tapped to harmonize a spell.
struct HarmonizeCreature {
    object: ObjectId,
    reduction: i64,
    /// Position of an earlier creature whose tap pays the same.
    like: Option<usize>,
    /// Whether the tap gives up no mana.
    free: bool,
}

pub(super) enum XAnnouncements {
    Menu,
    Scan(RangeInclusive<u8>),
}

impl PlayerPlayRules {
    pub(super) fn hand_route_only(&self, player: PlayerId, card: &Object) -> bool {
        card.owner == player
            && self.play_permissions.is_empty()
            && !card.play_permissions().any(|play| {
                play.from
                    .places()
                    .contains(&PlayScope::ThisCard(ZoneType::Hand))
            })
    }
}

struct AdditionalCountBounds {
    max: u8,
    only_reduces_mana: bool,
    sacrifices: Option<Vec<PermanentId>>,
}

impl AdditionalCountBounds {
    fn reservation(&self, count: u8) -> Option<(&[PermanentId], usize)> {
        self.sacrifices
            .as_deref()
            .map(|ids| (ids, usize::from(count)))
    }
}

#[derive(Clone, Copy)]
enum SpellPaymentProbe<'a> {
    Parts(&'a [CostComponent]),
    Sacrifices(&'a [PermanentId], usize),
}

impl SpellPaymentProbe<'_> {
    fn parts(&self) -> &[CostComponent] {
        match self {
            Self::Parts(parts) => parts,
            Self::Sacrifices(..) => &[],
        }
    }
}

impl Game {
    pub(crate) fn route_mana_value(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        route: PlayRoute,
        flash_cleanup_sacrifice: bool,
    ) -> Option<u8> {
        let spell = crate::cards::content_pack::spell_face(&self.state[object], profile)?;
        let permission = self.resolve_play_permission(object, route);
        let cast = self.priority_cast_choices(
            player,
            object,
            profile,
            route,
            spell,
            permission.as_ref(),
            flash_cleanup_sacrifice,
        )?;
        self.casting_mana_cost_with_permission(object, &cast, permission.as_ref())
            .map(|cost| cost.mana_value)
    }

    /// A price fixed by this offer that differs from the focused printing.
    pub(crate) fn priority_cast_price(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        route: Option<PlayRoute>,
        flash_cleanup_sacrifice: bool,
    ) -> Option<CastPrice> {
        let spell = crate::cards::content_pack::spell_face(&self.state[object], profile)?;
        let route = route.unwrap_or(PlayRoute::Hand);
        let permission = self.resolve_play_permission(object, route);
        let cast = self.priority_cast_choices(
            player,
            object,
            profile,
            route,
            spell,
            permission.as_ref(),
            flash_cleanup_sacrifice,
        )?;
        let free_cast = self.free_cast_offered(player, object, &cast);
        if cast.route.is_none()
            && !cast.announced_costs.has_flash_surcharge()
            && !matches!(profile, SpellProfile::Swapped(_) | SpellProfile::FaceDown)
            && !free_cast
            && !flash_cleanup_sacrifice
        {
            return None;
        }
        let mut price = self.priority_cast_terms(object, &cast, spell, permission.as_ref());
        let quote_required = free_cast
            || (cast.announced_costs.has_flash_surcharge()
                && self.alternative_cost_available(player, object, &cast));
        let quote = (quote_required || matches!(route, PlayRoute::Grant(_)))
            .then(|| self.fixed_cast_price(player, object, &cast))
            .flatten();
        let fixed = quote_required || quote.is_some();
        if fixed {
            price.mana = quote;
        }
        let surcharge = match cast
            .announced_costs
            .has_flash_surcharge()
            .then(|| spell.flash_surcharge())
            .flatten()
        {
            // A fixed price already includes a mana surcharge.
            Some(PaymentCost::Mana(extra)) => {
                if !fixed {
                    price.mana = price.mana.map(|cost| cost.plus(extra));
                }
                None
            }
            other => other,
        };
        price
            .additional
            .splice(0..0, spell.payment_costs().chain(surcharge).cloned());
        if matches!(cast.alternative, Some(CastAlternative::TextSwap(_))) {
            price
                .additional
                .extend(self.chosen_alternative(object, &cast)?.nonmana());
        }
        Some(price)
    }

    fn priority_cast_terms(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        spell: &PrintedCharacteristics,
        permission: Option<&PlayPermission<'_>>,
    ) -> CastPrice {
        CastPrice {
            mana: self.casting_mana_cost_with_permission(object, cast, permission),
            additional: permission
                .into_iter()
                .flat_map(|p| {
                    p.terms()
                        .additional_costs
                        .iter()
                        .cloned()
                        .chain(p.mana_value_payment(spell))
                })
                .collect(),
            spending: permission.and_then(|p| p.terms().spending),
            waterbend: permission.is_some_and(|p| p.terms().cost == PlayCost::WaterbendManaValue),
            leave_stack: cast.leave_stack,
            enters_with: permission.and_then(|p| p.terms().enters_with),
            warped: cast.alternative == Some(CastAlternative::Warp),
            cost_increase: permission.and_then(|p| p.terms().cost_increase.clone()),
            // Printed flashback and unmarked grants such as Iroh's share
            // the same stack-exit instruction (CR 702.34a).
            keyword: permission
                .and_then(PlayPermission::keyword)
                .filter(|&keyword| {
                    keyword != PlayKeyword::Flashback || cast.leave_stack != LeaveStack::Exile
                }),
            flash_cleanup_sacrifice: cast.flash_cleanup_sacrifice,
        }
    }

    fn priority_cast_choices(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        route: PlayRoute,
        spell: &PrintedCharacteristics,
        permission: Option<&PlayPermission<'_>>,
        flash_cleanup_sacrifice: bool,
    ) -> Option<CastChoices> {
        let base = if permission.is_none() && profile == SpellProfile::Front {
            CastChoices::default()
        } else if permission.and_then(PlayPermission::keyword) == Some(PlayKeyword::Warp) {
            CastChoices::default()
                .with_profile(profile)?
                .choose_alternative(CastAlternative::Warp)?
        } else {
            Self::play_terms_cast(profile, permission.map(PlayPermission::terms))?
        };
        let mut cast = CastChoices {
            route: (route != PlayRoute::Hand).then_some(route),
            flash_cleanup_sacrifice,
            leave_stack: if spell.keywords.has(Keyword::Aftermath) {
                LeaveStack::Exile
            } else {
                permission.map_or(LeaveStack::Normal, |p| p.terms().leave_stack)
            },
            limited_route: permission
                .and_then(PlayPermission::static_play)
                .is_some_and(|play| play.limit != PlayLimit::Unlimited),
            ..base
        };
        // A surcharge is mandatory only when this is the permission that
        // makes casting timely. Other flash grants still allow normal payment.
        if let Some((slot, cost)) = spell
            .additional_costs
            .iter()
            .enumerate()
            .find(|(_, cost)| matches!(cost, AdditionalCost::FlashSurcharge(_)))
            .filter(|_| {
                !self.can_cast_sorceries(player)
                    && !self.has_instant_timing_with_flash(
                        player,
                        object,
                        &cast,
                        self.granted_flash(object, &cast, permission),
                        None,
                    )
            })
        {
            cast.announced_costs.record_additional(slot, cost, 1);
        }
        // CR 702.190a: sneak makes a spell castable as an instant during its
        // caster's declare blockers step; the alternative cost is then forced.
        if self.can_sneak(player)
            && !self.has_instant_timing_with_flash(
                player,
                object,
                &cast,
                self.granted_flash(object, &cast, permission),
                None,
            )
        {
            if let Some(sneak) = self
                .alternative_costs(object, &cast)
                .iter()
                .position(|cost| cost.keyword() == Some(PlayKeyword::Sneak))
            {
                cast = cast
                    .clone()
                    .choose_alternative(CastAlternative::Cost(sneak))
                    .unwrap_or(cast);
            }
        }
        Some(cast)
    }

    /// CR 702.190a: during the caster's own declare blockers step they control
    /// an unblocked attacking creature to return.
    pub(super) fn can_sneak(&self, player: PlayerId) -> bool {
        self.is_active_player(player)
            && self.state.turn.current_step_kind() == StepKind::DeclareBlockers
            && self.unblocked_attackers().next().is_some()
    }

    pub(crate) fn is_unblocked_attacker(&self, permanent: PermanentId) -> bool {
        self.unblocked_attackers().any(|(id, _)| id == permanent)
    }

    pub(super) fn unblocked_attackers(
        &self,
    ) -> impl Iterator<Item = (PermanentId, Option<super::combat::AttackTarget>)> + '_ {
        self.state.combat.iter().flat_map(|combat| {
            combat
                .attack_targets
                .iter()
                .copied()
                .filter(|&(id, _)| !combat.is_blocked(id) && self.still_in_combat(id))
        })
    }

    /// CR 117.1, 304.5: the holder remains recorded during announcements
    /// and resolution. The published decision has already been taken at dispatch.
    pub(super) fn has_priority(&self, player: PlayerId) -> bool {
        let turn = &self.state.turn;
        self.state.priority.holder == player
            && !self.is_game_over()
            && self.state.opening().is_none()
            && turn.step_initialized
            && turn.turn_based_actions_complete
            && (super::turn::TurnState::step_has_priority(turn.current_step_kind())
                || turn.cleanup_priority)
            && self.state.suspended_decision.is_none()
            && self.pending_choice.is_none()
            && self.state.knowledge.library_top_announcement.is_none()
            && !self.state.priority.resolution_owed
    }

    pub fn can_cast_sorceries(&self, player: PlayerId) -> bool {
        // CR 117.1a, 307.1 — Sorcery-speed actions are available only to the active player
        // during a main phase with an empty stack.
        self.is_active_player(player)
            && self.stack_is_empty()
            && self.state.turn.can_cast_sorceries()
    }

    pub fn can_cast_instants(&self, _player: PlayerId) -> bool {
        // CR 117.1a — Any player with priority may cast an instant.
        true
    }

    pub fn can_play_land(&self, player: PlayerId, object: ObjectId, cast: &CastChoices) -> bool {
        // CR 305.1–3, 702.8a — Flash relaxes timing within the player's
        // own turn. Each play still uses the turn's land-play allowance.
        self.is_active_player(player)
            && (self.can_cast_sorceries(player) || self.has_instant_timing(player, object, cast))
            && self.land_play_available(player)
    }

    /// Whether the turn's land-play allowance is unspent (CR 305.2), apart
    /// from timing: a resolving instruction supplies its own (CR 305.3).
    pub(crate) fn land_play_available(&self, player: PlayerId) -> bool {
        let played = self.state.turn.lands_played;
        played == 0
            || self.player_has(player, &Modification::UnlimitedLandPlays)
            || played <= self.additional_land_plays(player)
    }

    fn additional_land_plays(&self, player: PlayerId) -> u32 {
        let land_play = Modification::AdditionalLandPlay;
        let granted = self
            .player_effects(player)
            .filter(|effect| effect.modification == land_play)
            .count();
        (granted + self.static_player_rules(player, &land_play)) as u32
    }

    pub fn can_pay_mana_cost(&self, player: PlayerId, cost: &ManaCost) -> bool {
        self.can_pay_automatic_mana(player, cost)
    }

    /// Whether `player` is restricted to casting spells from their hand.
    pub(crate) fn casts_only_from_hand(&self, player: PlayerId) -> bool {
        self.player_has(player, &Modification::CastOnlyFromHand)
    }

    /// Whether `player` can't play lands or cast spells from their hand.
    pub(crate) fn cant_play_from_hand(&self, player: PlayerId) -> bool {
        self.cant_play_from_hand_on(&self.layer_board(), player)
    }

    pub(super) fn cant_play_from_hand_on(
        &self,
        board: &super::statics::LayerBoard,
        player: PlayerId,
    ) -> bool {
        self.state
            .effects
            .has_player_effect(player, PlayerEffectRecord::CantPlayFromHand)
            || board.player_modifications[player.0].iter().any(|rule| {
                rule.modification == Modification::CantPlayFromHand && rule.applies(self)
            })
    }

    /// CR 116.2g, 702.139a: the revealed outside-game card may be put into hand
    /// as a special action during the owner's main phase with an empty stack.
    pub(super) fn take_companion_offer(&self, player: PlayerId) -> Option<ObjectId> {
        let card = self.state.players[player.0].companion?.card;
        let object = self.state.object_of(card);
        (self.state.is_outside_game(object)
            && self.state.priority.holder == player
            && self.decision_controller(player) == player
            && self.can_cast_sorceries(player)
            && self.can_pay_with_mana_abilities(player, &ManaCost::parse("3"), None))
        .then_some(object)
    }

    pub(super) fn take_companion(
        &mut self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), AgentError> {
        if self.take_companion_offer(player) != Some(object) {
            return Err(AgentError("companion cannot be taken now".into()));
        }
        let card = self.state.card_id(object).expect("offered companion");
        let cost = ManaCost::parse("3");
        self.begin_special_action_payment(
            player,
            object,
            CostComponent::mana(cost),
            Announcement::Companion,
            RootCompletion::TakeCompanion(card),
        )
    }

    pub(super) fn complete_companion(&mut self, player: PlayerId, card: CardId) {
        let object = self.state.object_of(card);
        let appearance = self.latest_appearance(object).expect("revealed companion");
        self.remember_outside_game_play(object);
        let _ = self.reveal_object_to_hand(appearance, player, Default::default());
        self.complete_announcement(Announcement::Companion);
        self.state.priority_mut().on_non_pass_action();
    }

    /// Whether `player` can cast spells only at sorcery timing (CR 307.5).
    pub(crate) fn casts_only_as_sorcery(&self, player: PlayerId) -> bool {
        self.player_has(player, &Modification::CastOnlyAsSorcery)
    }

    /// Routes opened by the object's zone, in offer order, before testing faces.
    fn play_routes<'a>(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        zone: Option<ZoneType>,
        rules: &PlayerPlayRules,
        grants: impl Iterator<Item = &'a PlayGrant>,
    ) -> smallvec::SmallVec<[(PlayRoute, Option<&'a PlayGrant>); 4]> {
        let card = &self.state[object];
        // `None` is outside the game (CR 400.11), where only a sideboard card
        // its owner chooses for themselves can be named.
        let playable = match zone {
            Some(zone) => matches!(
                zone,
                ZoneType::Hand | ZoneType::Exile | ZoneType::Graveyard | ZoneType::Library
            ),
            None => {
                self.decision_controller(player) == player
                    && self.outside_game_card(player, object).is_some()
            }
        };
        if !playable {
            return smallvec::SmallVec::new();
        }
        let this_card = |play: &crate::state::permission::StaticPlay| {
            zone.is_some_and(|zone| play.from.places().contains(&PlayScope::ThisCard(zone)))
        };
        let hand = zone == Some(ZoneType::Hand) && card.owner == player;
        if zone == Some(ZoneType::Hand) && rules.hand_route_only(player, card) {
            return smallvec::smallvec![(PlayRoute::Hand, None)];
        }
        let mut routes = smallvec::SmallVec::new();
        if hand {
            routes.push((PlayRoute::Hand, None));
        }
        // Turn-gated grants open on a later turn. All routes check shared timing
        // and condition once the face has been selected.
        for grant in grants {
            if zone.is_some()
                && self.grant_player(grant) == Some(player)
                && grant
                    .after_turn()
                    .is_none_or(|turn| self.state.turn.turn_number > turn)
            {
                routes.push((PlayRoute::Grant(grant.key), Some(grant)));
            }
        }
        if card.owner == player {
            for (slot, ability) in self.functioning_object_statics_indexed(object) {
                if ability.play_permission().is_some_and(this_card) {
                    routes.push((
                        PlayRoute::SelfCard(u8::try_from(slot).expect("static ability slot")),
                        None,
                    ));
                }
            }
        }

        // CR 607.2a, 607.5. Several permissions can ask about the same exile
        // appearance. Collect its links once, retaining every ability set and
        // turn. A lone permission can stop at the first match.
        let mut links: Option<smallvec::SmallVec<[&ExileLink; 2]>> = None;
        let mut is_exiled_with = |source, this_turn: bool| {
            let matches = |link: &ExileLink| {
                link.source == source
                    && (!this_turn || link.turn == self.state.turn.turn_number)
                    && link.ability_set == self.printed_ability_set(source)
            };
            let mut candidates = self
                .state
                .exile_links
                .iter()
                .filter(|link| link.exiled_object == object);
            if rules.play_permissions.len() == 1 {
                return candidates.any(matches);
            }
            links
                .get_or_insert_with(|| candidates.collect())
                .iter()
                .copied()
                .any(matches)
        };
        let mut statics = Vec::new();
        for entry in &rules.play_permissions {
            let play = &entry.ability;
            let owner = card.owner;
            let order = play.from.places().iter().find_map(|place| match *place {
                PlayScope::Zone {
                    zone: from,
                    owner: who,
                } if zone == Some(from) && who.includes(entry.controller, owner) => Some(u8::from(
                    play.limit == PlayLimit::OncePerPermanentTypeEachTurn,
                )),
                PlayScope::LibraryTop { owner: who }
                    if zone == Some(ZoneType::Library)
                        && who.includes(entry.controller, owner)
                        && self.state.zones.top(ZoneType::Library, owner) == Some(object) =>
                {
                    Some(u8::from(play.limit != PlayLimit::Unlimited))
                }
                PlayScope::ExiledWithSource {
                    owner: who,
                    this_turn,
                } if zone == Some(ZoneType::Exile)
                    && who.includes(entry.controller, owner)
                    && is_exiled_with(entry.source, this_turn) =>
                {
                    Some(0)
                }
                PlayScope::ExiledWithChosen
                    if zone == Some(ZoneType::Exile)
                        && self.is_exiled_with_emblem_named(object, entry.source) =>
                {
                    Some(0)
                }
                PlayScope::ExiledWithCounter {
                    counter,
                    owner: who,
                } if zone == Some(ZoneType::Exile)
                    && who.includes(entry.controller, owner)
                    && self
                        .state
                        .object_counters
                        .get(&object)
                        .is_some_and(|counters| counters.get(counter) > 0) =>
                {
                    Some(1)
                }
                PlayScope::OutsideGame if zone.is_none() && owner == entry.controller => Some(0),
                _ => None,
            });
            let Some(order) = order else { continue };
            if play.limit == PlayLimit::OncePerPermanentTypeEachTurn {
                let Some(face) = crate::cards::content_pack::spell_face(card, profile) else {
                    continue;
                };
                // Only the Land permission plays a land face, including artifact lands (CR 305.9).
                for &kind in &face.types.types {
                    if face.types.is_land() && kind != CardType::Land
                        || matches!(
                            kind,
                            CardType::Instant | CardType::Sorcery | CardType::Kindred
                        )
                    {
                        continue;
                    }
                    statics.push((order, entry.route(Some(kind))));
                }
            } else {
                statics.push((order, entry.route(None)));
            }
        }
        statics.sort_by_key(|(order, _)| *order);
        routes.extend(
            statics
                .into_iter()
                .map(|(_, route)| route)
                .filter(|route| !self.play_route_spent(player, *route))
                .map(|route| (route, None)),
        );
        routes
    }

    /// Split second on the stack, or a rule that forbids casting spells and activating
    /// nonmana abilities for `player`. It is the same for every
    /// object, so an offer scan answers it once.
    pub(super) fn nonmana_priority_locked(&self, player: PlayerId) -> bool {
        self.priority_activation_lock(player, None) != super::effects::ActivationLock::None
    }

    fn activation_locked(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: &ActivatedAbilityDefinition,
    ) -> bool {
        let board = self.layer_board();
        self.priority_activation_lock(player, Some(&board))
            .max(self.source_activation_lock_on(&board, object))
            .prohibits(ability)
            || (self.has_activation_bars(&board, player)
                && self
                    .state
                    .permanent_of(object)
                    .is_some_and(|id| self.activation_barred_for(&board, player, id)))
    }

    pub(super) fn split_second_on_stack(&self) -> bool {
        self.state.stack_objects.iter().any(|item| {
            matches!(item, crate::state::stack_object::StackObject::Spell(spell)
                if self.spell_keywords(spell.object, spell.controller).has(Keyword::SplitSecond))
        })
    }

    /// Restrictions on this spell. The player-wide lock is checked once per offer scan.
    pub(super) fn cast_source_prohibited(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> bool {
        self.functioning_object_statics(object).any(|ability| {
            matches!(ability, StaticAbility::CastOnlyIf(condition)
                if !self.check_source_condition(condition, player, object))
        }) || self.cast_zone_prohibits(
            player,
            object,
            cast.profile,
            cast.spell(&self.state[object]),
        )
    }

    /// Even a separate permission must respect Fuse's own-hand restriction
    /// and Aftermath's graveyard restriction (CR 702.102a, 702.127a).
    pub(super) fn cast_zone_prohibits(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        spell: &PrintedCharacteristics,
    ) -> bool {
        (profile == SpellProfile::SplitFused
            && (self.state[object].owner != player
                || self.casting_zone(object) != Some(ZoneType::Hand)))
            || (spell.keywords.has(Keyword::Aftermath)
                && self.casting_zone(object) != Some(ZoneType::Graveyard))
    }

    /// Whether the cast's route permits its selected face: a library or
    /// graveyard permission tests the characteristics of that face.
    pub(super) fn play_terms_permit_face(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        face: &PrintedCharacteristics,
        terms: &PlayTerms,
        asker: Asker<'_>,
    ) -> bool {
        let transforming_back = profile == SpellProfile::BackFace && !self.state[object].modal_back;
        let permitted_face = match terms.face {
            PlayFace::Any => !transforming_back,
            PlayFace::FrontOnly => matches!(
                profile,
                SpellProfile::Front
                    | SpellProfile::SplitLeft
                    | SpellProfile::SplitRight
                    | SpellProfile::SplitFused
                    | SpellProfile::Prototype
            ),
            PlayFace::TransformedBack => transforming_back,
            PlayFace::AdventureOnly => profile == SpellProfile::Adventure,
            PlayFace::BestowOnly => {
                profile == SpellProfile::Swapped(crate::state::card::TextSwap::Bestow)
            }
        };
        if !permitted_face
            || self.cast_zone_prohibits(player, object, profile, face)
            || !Self::play_cost_permits_profile(profile, &terms.cost)
            || (face.types.is_land() && !terms.play_lands)
        {
            return false;
        }
        if terms.predicate.is_default() {
            return true;
        }
        // CR 202.3e, 601.2b: an announced X may meet a mana value floor.
        // Leave that bound to `legal_x_values`.
        let mut predicate = Cow::Borrowed(&terms.predicate);
        if predicate.min_mana_value().is_some()
            && face.mana_cost.as_ref().is_some_and(|cost| cost.x > 0)
        {
            predicate = Cow::Owned(predicate.with(|w| w.min_mana_value = None));
            if predicate.is_default() {
                return true;
            }
        }
        CastChoices {
            profile,
            ..CastChoices::default()
        }
        .matches_spell(self, object, &predicate, asker)
    }

    // CR 118.9a: test for competing alternatives without building a cast.
    fn play_cost_permits_profile(profile: SpellProfile, cost: &PlayCost) -> bool {
        CastChoices::profile_alternative(profile).is_none() || !cost.is_alternative()
    }

    /// Fix the cost required by the face and the route. Refuse a cost-replacing
    /// permission on changed text, which already takes an alternative.
    fn play_terms_cast(profile: SpellProfile, terms: Option<&PlayTerms>) -> Option<CastChoices> {
        let cast = CastChoices::default().with_profile(profile)?;
        match terms.map(|terms| &terms.cost) {
            Some(PlayCost::WithoutPayingManaCost) => cast.choose_alternative(CastAlternative::Free),
            Some(cost) if cost.is_alternative() => {
                cast.choose_alternative(CastAlternative::Permission)
            }
            _ => Some(cast),
        }
    }

    fn permission_permits_spell(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        face: &PrintedCharacteristics,
        permission: &PlayPermission<'_>,
    ) -> bool {
        let (asker, controller) = match permission {
            PlayPermission::Static(entry) => (
                Asker::Linked(self.linked_to_printed(entry.source)),
                entry.controller,
            ),
            PlayPermission::Printed(_) => (Asker::Linked(self.linked_to_printed(object)), player),
            PlayPermission::Grant(_) => (Asker::SourceNotKept, player),
        };
        let terms = permission.terms();
        (!terms.sorcery_only || self.can_cast_sorceries(player))
            && (!terms.own_turn_only || self.active_player() == player)
            // CR 702.190a: a granted sneak needs its timing and a creature to return.
            && (permission.keyword() != Some(PlayKeyword::Sneak) || self.can_sneak(player))
            && self.play_terms_permit_face(player, object, profile, face, terms, asker)
            && terms.max_mana_value.as_ref().is_none_or(|limit| {
                i32::from(face.mana_cost.as_ref().map_or(0, |cost| cost.mana_value))
                    <= self.play_limit(limit, controller)
            })
            && terms.condition.as_ref().is_none_or(|condition| {
                // A grant linked to its source asks about that exact object.
                let linked = match permission {
                    PlayPermission::Grant(grant) => grant.source,
                    PlayPermission::Static(entry) => Some(entry.source),
                    PlayPermission::Printed(_) => None,
                };
                match linked {
                    Some(source) => self.check_source_condition(condition, controller, source),
                    None => self.check_static_condition(condition, controller),
                }
            })
    }

    /// A permission's mana value limit, asked for each card it may play.
    fn play_limit(&self, limit: &EffectValue, controller: PlayerId) -> i32 {
        match limit {
            EffectValue::Objects { of, in_zone: None } => of.as_each_you_control(),
            _ => None,
        }
        .map_or_else(
            || self.controller_value(limit, controller),
            |predicate| {
                i32::from(self.controlled_matches(controller, predicate, Asker::SourceNotKept))
            },
        )
    }

    /// Name the first unlimited permission admitting each distinct cast of a face.
    /// Return the route's flash permission with the cast for the timing check.
    /// Exact grants and spent-per-turn routes remain separately selectable.
    pub(super) fn permitted_priority_casts<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        rules: &PlayerPlayRules,
        hand_barred: bool,
        grants: impl Iterator<Item = &'a PlayGrant>,
    ) -> impl Iterator<Item = (CastChoices, bool)> + 'a {
        let zone = self.state.zones.zone_of(object);
        let routes = self.play_routes(player, object, profile, zone, rules, grants);
        let card = &self.state[object];
        let spell = (!routes.is_empty() && (zone != Some(ZoneType::Hand) || !hand_barred))
            .then(|| crate::cards::content_pack::spell_face(card, profile))
            .flatten()
            .filter(|face| {
                !self.cast_zone_prohibits(player, object, profile, face)
                    && ((zone == Some(ZoneType::Hand) && card.owner == player)
                        || face.types.is_land()
                        || !self.casts_only_from_hand(player))
            });
        let compare = routes.len() > 1;
        let mut admitted = Vec::new();
        let mut zone_casts = (0..routes.len()).filter_map(move |index| {
            let spell = spell?;
            let (route, grant) = routes[index];
            if route == PlayRoute::Hand {
                return (profile != SpellProfile::BackFace || card.modal_back)
                    .then(|| {
                        self.priority_cast_choices(
                            player, object, profile, route, spell, None, false,
                        )
                    })
                    .flatten()
                    .map(|cast| (cast, None));
            }
            let resolved = grant
                .map(PlayPermission::Grant)
                .or_else(|| self.resolve_play_permission(object, route));
            let permission = resolved.as_ref()?;
            if !self.permission_permits_spell(player, object, profile, spell, permission) {
                return None;
            }
            let cast = self.priority_cast_choices(
                player,
                object,
                profile,
                route,
                spell,
                Some(permission),
                false,
            )?;
            if compare
                && matches!(route, PlayRoute::Static { .. } | PlayRoute::SelfCard(_))
                && !cast.limited_route
            {
                let signature = RouteCast {
                    price: self.priority_cast_terms(object, &cast, spell, Some(permission)),
                    instant_timing: self.has_instant_timing_with_flash(
                        player,
                        object,
                        &cast,
                        self.granted_flash(object, &cast, Some(permission)),
                        None,
                    ),
                    alternative_cost: self.alternative_cost_available(player, object, &cast),
                    flash_surcharge: cast.announced_costs.has_flash_surcharge(),
                };
                if admitted.contains(&signature) {
                    return None;
                }
                admitted.push(signature);
            }
            Some((cast, resolved))
        });
        // CR 117.1a, 603.7a: the spell's cleanup permission applies outside
        // sorcery timing, independently of any other route granting flash.
        let cleanup = spell.is_some_and(|face| {
            !self.can_cast_sorceries(player)
                && face
                    .statics
                    .contains(&StaticAbility::FlashWithCleanupSacrifice)
                && self.object_ability_functions(
                    object,
                    crate::flow::functioning_abilities::FunctionZones::Casting,
                )
                && !self.casts_only_as_sorcery(player)
        });
        // Only a spell with two timing permissions needs a second visit.
        // Keep the resolved permission for that visit.
        let mut pending_cleanup: Option<(PlayRoute, Option<PlayPermission<'_>>)> = None;
        std::iter::from_fn(move || loop {
            if let Some((route, permission)) = pending_cleanup.take() {
                if let Some(cleanup) = self.priority_cast_choices(
                    player,
                    object,
                    profile,
                    route,
                    spell?,
                    permission.as_ref(),
                    true,
                ) {
                    return Some((cleanup, true));
                }
            }
            let (cast, permission) = zone_casts.next()?;
            let flash = self.granted_flash(object, &cast, permission.as_ref());
            if !cleanup {
                return Some((cast, flash));
            }
            pending_cleanup = Some((cast.route.unwrap_or(PlayRoute::Hand), permission));
            if self.has_instant_timing_with_flash(player, object, &cast, flash, None) {
                return Some((cast, flash));
            }
        })
    }

    pub(crate) fn selected_priority_cast(
        &self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        selected: Option<PlayRoute>,
        flash_cleanup_sacrifice: bool,
    ) -> Result<CastChoices, AgentError> {
        let board = self.layer_board();
        let mut casts = self
            .permitted_priority_casts(
                player,
                object,
                profile,
                &board.play_rules[player.0],
                self.cant_play_from_hand_on(&board, player),
                self.issued_grants(object),
            )
            .map(|(cast, _)| cast)
            .filter(|cast| cast.flash_cleanup_sacrifice == flash_cleanup_sacrifice);
        match selected {
            Some(route) => casts.find(|cast| cast.route.unwrap_or(PlayRoute::Hand) == route),
            None => casts.next().filter(|_| casts.next().is_none()),
        }
        .ok_or_else(|| AgentError("missing or ambiguous play permission".into()))
    }

    /// The route a priority play uses, including the lone permission a
    /// single-route Command leaves unnamed. None for an ordinary hand play
    /// and for every other action.
    pub(crate) fn resolved_play_route(&self, action: &Action) -> Option<PlayRoute> {
        let (Action::CastSpell {
            player,
            object,
            route,
            profile,
            ..
        }
        | Action::PlayLand {
            player,
            object,
            route,
            profile,
        }) = action
        else {
            return None;
        };
        // A resolution cast (CR 608.2g) is authorized by the resolving
        // instruction, never by a priority route the object also holds or
        // an action names.
        if self.state.suspended_decision.is_some() {
            return None;
        }
        if route.is_some() {
            return *route;
        }
        // A lone hand route is the ordinary play; overlap always names a route.
        if self.state.zones.zone_of(*object) == Some(ZoneType::Hand)
            && self.state[*object].owner == *player
        {
            return None;
        }
        self.selected_priority_cast(
            *player,
            *object,
            *profile,
            None,
            action.flash_cleanup_sacrifice(),
        )
        .ok()?
        .route
    }

    /// Record a once-each-turn permission's use; a permission is counted
    /// per exact source permanent, so a new appearance has a fresh one.
    pub(super) fn spend_play_route(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) {
        if let Some(PlayRoute::Grant(key)) = cast.route {
            self.state
                .cast_permissions_mut()
                .consume_group_of(object, key);
        }
        if cast.limited_route {
            if let Some(route) = cast.route {
                self.state
                    .cast_permissions_mut()
                    .spent_types
                    .push((player, route));
            }
        }
    }

    fn play_route_spent(&self, player: PlayerId, route: PlayRoute) -> bool {
        self.state
            .cast_permissions
            .spent_types
            .contains(&(player, route))
    }

    /// CR 114.4: `object` is exiled with an object the emblem `emblem` names.
    fn is_exiled_with_emblem_named(&self, object: ObjectId, emblem: ObjectId) -> bool {
        let Some(crate::state::permanent::ValueChoice::Objects(named)) =
            self.state[emblem].chosen_value()
        else {
            return false;
        };
        self.state
            .exile_links
            .iter()
            .any(|link| link.exiled_object == object && named.contains(&link.source))
    }

    /// The selected mana or alternative cost, before announcing X or applying
    /// additional costs and reductions. Announcement and payment share this
    /// choice so a fixed alternative cost cannot grant a free value of X.
    pub(crate) fn casting_mana_cost(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<ManaCost> {
        let permission = matches!(
            cast.alternative,
            Some(CastAlternative::Permission | CastAlternative::Warp)
        )
        .then(|| self.cast_play_permission(object, cast))
        .flatten();
        self.casting_mana_cost_with_permission(object, cast, permission.as_ref())
    }

    fn casting_mana_cost_with_permission(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        permission: Option<&PlayPermission<'_>>,
    ) -> Option<ManaCost> {
        let spell = cast.spell(&self.state[object]);
        match cast.alternative {
            Some(
                CastAlternative::Free
                | CastAlternative::PayCountersManaValue(_)
                | CastAlternative::Discard,
            ) => Some(ManaCost::default()),
            Some(CastAlternative::Mana(mana)) => Some(mana.cost()),
            // CR 702.96a, 702.148a: the keyword's cost replaces the mana cost
            // wherever the card is cast from; face admission refuses other
            // alternatives.
            Some(CastAlternative::TextSwap(keyword)) => spell
                .text_swap_alternative(keyword)
                .map(AlternativeCost::mana),
            // CR 702.37c, 708.4: casting face down costs {3}.
            Some(CastAlternative::FaceDown) => Some(ManaCost::parse("{3}")),
            Some(CastAlternative::Cost(index)) => self
                .alternative_costs(object, cast)
                .get(index)
                .map(AlternativeCost::mana),
            Some(CastAlternative::Permission | CastAlternative::Warp) | None => match permission {
                Some(permission) => permission.mana_cost(spell),
                None => spell.mana_cost.clone(),
            },
        }
    }

    pub(crate) fn cast_origin_zone(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<ZoneType> {
        match cast.origin {
            Some(origin) => origin.zone,
            None => self.state.zones.zone_of(object),
        }
    }

    /// The zone the announced spell left, or the zone the card is still in
    /// before the cast (CR 601.2a). `None` is outside the game (CR 400.11).
    pub(super) fn casting_zone(&self, object: ObjectId) -> Option<ZoneType> {
        match self.state.zones.zone_of(object) {
            Some(ZoneType::Stack) | None => self
                .spell_on_stack(object)
                .and_then(|spell| spell.cast_from),
            zone => zone,
        }
    }

    /// Alternatives are fixed before targeting (CR 601.2b).
    pub(crate) fn spell_cost_branches(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<Vec<CostComponent>> {
        self.spell_cost_branches_targeting(object, cast, None)
    }

    /// [`Self::spell_cost_branches`] once `targets` are chosen (CR 601.2c, f);
    /// before then a cost read from them is owed as zero.
    pub(crate) fn spell_cost_branches_targeting(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> Vec<Vec<CostComponent>> {
        let spell = cast.spell(&self.state[object]);
        let escalate = spell
            .spell_modes()
            .and_then(|modes| modes.escalate.as_deref());
        let extra_modes = cast.priced_modes.count_ones().saturating_sub(1);
        if (escalate.is_none() || extra_modes == 0)
            && spell.additional_costs.is_empty()
            && cast.alternative.is_none()
            && cast.route.is_none()
            && cast.announced_costs.is_empty()
        {
            return Vec::new();
        }
        let permission = self.cast_play_permission(object, cast);
        let mut components = Vec::new();
        if let Some(cost) = self.cast_nonmana(object, cast) {
            let toward = match self.cast_keyword(object, cast) {
                Some(PlayKeyword::BeamMeUp) => Toward::BeamMeUp,
                _ => Toward::Alternative,
            };
            components.extend(CostComponent::resolving_toward(&cost, toward));
        }
        let mut owe = |cost: &PaymentCost| match cost {
            // CR 701.59a, 601.2c, f: read once targets are chosen; zero before.
            PaymentCost::CollectEvidenceValue(value) => {
                components.push(CostComponent::CollectEvidence {
                    min_value: self.announced_value(value, object, cast.x.into(), targets) as u16,
                    value: 0,
                    linked: false,
                })
            }
            _ => components.extend(CostComponent::for_cast(cost, cast.x)),
        };
        spell.payment_costs().for_each(&mut owe);
        // Costs lock before payment can move a revealed card out of hand.
        for (_, revealed) in cast.announced_costs.spliced() {
            if let Some((_, cost)) = revealed.and_then(|id| self.splice_ability(id)) {
                owe(cost);
            }
        }
        cast.announced_costs
            .printed_payments(spell)
            .for_each(&mut owe);
        if let Some(cost) = escalate {
            for _ in 0..extra_modes {
                owe(cost);
            }
        }
        if let Some(permission) = &permission {
            permission
                .terms()
                .additional_costs
                .iter()
                .for_each(&mut owe);
            permission
                .mana_value_payment(spell)
                .iter()
                .for_each(&mut owe);
        }
        if cast.announced_costs.paid_count(AdditionalCostKind::Bargain) > 0 {
            components.extend(CostComponent::resolving_toward(
                &PaymentCost::bargain(),
                Toward::Bargain,
            ));
        }
        if cast.announced_costs.was_evidence_collected() {
            if let Some(value) = spell.additional_costs.iter().find_map(|cost| match cost {
                AdditionalCost::CollectEvidence(value) => Some(*value),
                _ => None,
            }) {
                components.extend(CostComponent::for_cast(
                    &PaymentCost::CollectEvidence(value),
                    cast.x,
                ));
            }
        }
        for instance in self.paid_casualty(object, cast) {
            components.push(CostComponent::Sacrifice(instance.cost(), Toward::Casualty));
        }
        let conspire = cast.announced_costs.conspire_grants().count();
        if conspire > 0 {
            components.push(CostComponent::Tap(
                Self::conspire_taps(spell, conspire, self.global_added_colors()),
                Toward::Conspire,
            ));
        }

        components.dedup_by(CostComponent::merge_hand_exiles);
        if components.is_empty() {
            Vec::new()
        } else if components
            .iter()
            .any(|component| matches!(component, CostComponent::AnyOf(_)))
        {
            CostComponent::alternatives(components)
        } else {
            vec![components]
        }
    }

    /// Two creatures sharing a color with `spell` for each of `instances`
    /// paid instances of conspire (CR 702.78a).
    fn conspire_taps(
        spell: &PrintedCharacteristics,
        instances: usize,
        added_colors: u8,
    ) -> crate::state::card::TapCost {
        let colors = spell.color_bits() | added_colors;
        crate::state::card::TapCost {
            predicate: CardPredicate::creature().with(|fields| {
                fields.colors_any = Color::COLORS
                    .into_iter()
                    .filter(|color| colors & color.bit() != 0)
                    .collect()
            }),
            count: 2 * instances,
            another: false,
        }
    }

    pub(super) fn conspire_grants(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> smallvec::SmallVec<[CostGrant; 2]> {
        let mut grants = smallvec::SmallVec::new();
        if !self.with_layer_board(|board| board.has_feature(BoardFeature::SpellsHaveConspire)) {
            return grants;
        }
        self.for_each_functioning_static(Some(player), |source, ability| {
            if let StaticAbility::SpellsHaveConspire { predicate } = ability {
                if cast.matches_spell(self, object, predicate, Asker::Source(source.object)) {
                    grants.push(CostGrant {
                        source: source.object,
                        key: self.static_grant_key(source),
                    });
                }
            }
        });
        grants
    }

    /// Offer one more conspire payment, if the spell has an unpaid instance
    /// that can be paid.
    fn settle_conspire(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        index: usize,
    ) -> SettledChoice {
        if let Some(&grant) = self.conspire_grants(player, object, &cast).get(index) {
            if (cast.spell(&self.state[object]).color_bits() | self.global_added_colors()) == 0 {
                return SettledChoice::Fixed(cast);
            }
            let paid = cast.with_grant(AnnouncedCost::Conspire(grant));
            if self.payable_cast_branch(player, object, &paid).is_some() {
                return SettledChoice::Ask {
                    cast,
                    step: CastChoiceStep::Conspire(index),
                };
            }
        }
        SettledChoice::Fixed(cast)
    }

    pub(crate) fn spell_extra_costs(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> Vec<CostComponent> {
        self.spell_cost_branches_targeting(object, cast, targets)
            .into_iter()
            .nth(cast.additional_cost.unwrap_or(0))
            .unwrap_or_default()
    }

    /// A cost amount read from the spell's chosen `targets` (CR 601.2c, f).
    fn announced_value(
        &self,
        value: &EffectValue,
        object: ObjectId,
        x: i32,
        targets: Option<&[Target]>,
    ) -> i32 {
        let mut frame = Frame::at_announcement(
            self.state[object].owner,
            Some(AbilitySource::exact(object)),
            x,
            false,
        );
        frame.targets.slots = targets
            .unwrap_or_default()
            .iter()
            .map(|&target| ResolutionTarget {
                target,
                clause: ClauseId::default(),
                legal: true,
                division: 0,
            })
            .collect();
        self.effect_value(value, &frame)
            .clamp(0, i32::from(u16::MAX))
    }

    /// The mana obligation before hybrid choices that affect the total cost.
    pub(crate) fn unpriced_spell_cost(
        &self,
        caster: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<ManaCost> {
        self.unpriced_spell_cost_with(
            caster,
            object,
            cast,
            &self.spell_extra_costs(object, cast, None),
        )
    }

    /// The spell as announced (CR 601.2), with the creature types a global
    /// addition gives it (CR 613.1d; Leyline of Transformation).
    fn announced_spell_snapshot(
        &self,
        caster: PlayerId,
        object: ObjectId,
        card: &Arc<PrintedCharacteristics>,
    ) -> SpellSnapshot {
        if !card.types.is_creature() {
            return SpellSnapshot(Arc::clone(card));
        }
        let added: Vec<_> = self
            .spell_creature_types(object, Some(caster))
            .into_iter()
            .filter(|t| !card.has_subtype(t.as_str()))
            .collect();
        if added.is_empty() {
            return SpellSnapshot(Arc::clone(card));
        }
        let mut printed = (**card).clone();
        printed.subtypes.extend(added);
        SpellSnapshot(Arc::new(printed))
    }

    /// [`Game::unpriced_spell_cost`] with `extra`, the selected branch of
    /// [`Game::spell_cost_branches`], already computed by the caller.
    fn unpriced_spell_cost_with(
        &self,
        caster: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        extra: &[CostComponent],
    ) -> Option<ManaCost> {
        let card_ref = cast.spell(&self.state[object]);
        let mut cost = self.casting_mana_cost(object, cast)?;
        cost.announce_x(cast.x);
        cost.purpose = SpendingContext::Cast {
            spell: self.announced_spell_snapshot(caster, object, card_ref),
            from: self.casting_zone(object),
            x: cast.x,
            added_colors: self.global_added_colors(),
            no_mana: card_ref
                .statics
                .contains(&StaticAbility::CantSpendManaToCast),
            face_down: cast.profile == SpellProfile::FaceDown,
        };
        for component in extra {
            if let CostComponent::Mana { cost: extra, .. } = component {
                cost = cost.plus(&extra.with_x(cast.x));
            }
        }
        for (slot, _, count) in cast.announced_costs.printed() {
            if let Some(AdditionalCost::Replicate(replicate)) = card_ref.additional_costs.get(slot)
            {
                for _ in 0..count {
                    cost = cost.plus(replicate);
                }
            }
        }
        if let Some(rule) = card_ref.spell_modes() {
            for (mode, price) in rule.costs.iter().enumerate() {
                if cast.priced_modes & mode_bit(mode) != 0 {
                    cost = cost.plus(price);
                }
            }
        }
        Some(cost)
    }

    /// The choices of a land play (`land`) or a cast of `profile` through
    /// `selected`, before timing: the player holds priority with no choice
    /// pending, the face is a land exactly when `land` (CR 305.9) and its
    /// route permits it.
    fn priority_play(
        &self,
        player: PlayerId,
        object: ObjectId,
        selected: Option<PlayRoute>,
        profile: SpellProfile,
        land: bool,
        flash_cleanup_sacrifice: bool,
    ) -> Result<CastChoices, AgentError> {
        if self.pending_choice.is_some() {
            return Err(AgentError("a choice is already pending".to_string()));
        }
        if self.state.priority.holder != player {
            return Err(AgentError("player does not have priority".to_string()));
        }
        let cast = self.selected_priority_cast(
            player,
            object,
            profile,
            selected,
            flash_cleanup_sacrifice,
        )?;
        if cast.spell(&self.state[object]).types.is_land() != land {
            return Err(AgentError(if land {
                "only land faces can be played".into()
            } else {
                "land faces cannot be cast".into()
            }));
        }
        Ok(cast)
    }

    pub(crate) fn play_land(
        &mut self,
        player: PlayerId,
        card: CardId,
        selected: Option<PlayRoute>,
        profile: SpellProfile,
    ) -> Result<(), AgentError> {
        let object = self.state.object_of(card);
        let cast = self.priority_play(player, object, selected, profile, true, false)?;
        if !self.can_play_land(player, object, &cast) {
            return Err(AgentError("cannot play land now".to_string()));
        }

        let permission = self.cast_play_permission(object, &cast);
        let tapped = permission
            .as_ref()
            .is_some_and(|permission| permission.terms().lands_enter_tapped);
        let entry_modifications = permission
            .as_ref()
            .map(|permission| self.play_entry_modifications(player, permission.terms()))
            .unwrap_or_default();
        self.announce(Announcement::Land, |game| {
            game.spend_play_route(player, object, &cast);
            if let Some(sink) = game.presentation.as_deref_mut() {
                sink.land_play = Some(object);
            }
            game.commit_land_play(player, object, profile, tapped, entry_modifications)
        })
    }

    /// What a permanent played under `terms` gains as it enters (CR 611.2a).
    fn play_entry_modifications(&self, player: PlayerId, terms: &PlayTerms) -> Vec<Modification> {
        let frame = Frame::new(player, Vec::new());
        terms
            .entry_modifications
            .iter()
            .map(|m| m.resolve(|value| self.effect_value(value, &frame)))
            .collect()
    }

    fn record_play_outside_hand(&mut self, player: PlayerId, exiled_card: bool) {
        super::turn::saturating_bump(
            &mut self
                .state
                .record_player(player, PlayerHistoryFact::PlaysOutsideHand)
                .plays_outside_hand,
            1,
        );
        if exiled_card {
            super::turn::saturating_bump(
                &mut self
                    .state
                    .record_player(player, PlayerHistoryFact::PlaysFromExile)
                    .plays_from_exile,
                1,
            );
        }
    }

    /// CR 305.2 — Each land play uses the turn's allowance and completes
    /// after its battlefield entry, including any replacement choices.
    pub(super) fn commit_land_play(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        profile: SpellProfile,
        tapped: bool,
        modifications: Vec<Modification>,
    ) -> Result<(), AgentError> {
        let controller = (self.state[object].owner != player).then_some(player);
        let from = self.state.zones.zone_of(object);
        if from.is_none() {
            self.remember_outside_game_play(object);
        }
        self.start_public_land_play(player, object);
        self.state.record_land_play();
        if from != Some(ZoneType::Hand) || controller.is_some() {
            self.state
                .events_mut()
                .push(GameEvent::LandPlayedOutsideHand { player });
            self.record_play_outside_hand(player, from == Some(ZoneType::Exile));
        }
        if crate::cards::content_pack::spell_face(&self.state[object], profile)
            .is_some_and(|face| face.types.is_creature())
        {
            self.end_next_creature_cast_flash(player, true);
        }
        if self.state.zones.zone_of(object) == Some(ZoneType::Exile) {
            self.emit_trigger_event(GameEvent::ExiledCardPlayed {
                player,
                exiled: object,
            });
        }
        let mut frame = Frame::new(player, Vec::new());
        frame.batch = Some(self.event_batch(
            EventBinding::None,
            [self.zone_move_proposal(
                object,
                ZoneType::Battlefield,
                ZoneEntry {
                    controller,
                    tapped,
                    face: EntryFace::played_as(profile, &self.state[object]),
                    library_departure: LibraryDeparture::top_if(self.is_library_top(object)),
                    entry_modifications: (!modifications.is_empty()).then(|| {
                        Arc::new(super::proposed_event::EntryModifications {
                            modifications,
                            source: None,
                            controller: player,
                            conditional_counters: Vec::new(),
                        })
                    }),
                    ..Default::default()
                },
            )],
        ));
        let root = self
            .state
            .card_of(object)
            .map_or(RootCompletion::Priority, |card| RootCompletion::PlayLand {
                card,
                from,
            });
        self.run_execution(frame.with_root(root))
    }

    pub(crate) fn cast_spell_action(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        selected: Option<PlayRoute>,
        profile: SpellProfile,
        flash_cleanup_sacrifice: bool,
    ) -> Result<(), AgentError> {
        self.state
            .object(object)
            .map_err(|_| AgentError("spell must name a current object".into()))?;
        let cast = self.priority_play(
            player,
            object,
            selected,
            profile,
            false,
            flash_cleanup_sacrifice,
        )?;
        if self.has_instant_timing(player, object, &cast) {
            if !self.can_cast_instants(player) {
                return Err(AgentError("cannot cast instant now".to_string()));
            }
        } else if !self.can_cast_sorceries(player) {
            return Err(AgentError(
                "cannot cast sorcery-speed spell now".to_string(),
            ));
        }

        self.begin_cast(player, object, cast)
    }

    /// Ordinary restrictions apply before announcement. A free alternative
    /// is checked alongside the paid branch once the spell is on the stack.
    pub(super) fn check_cast_start(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        prohibitions: &[CastProhibition],
    ) -> Result<(), AgentError> {
        if self.cast_source_prohibited(player, object, cast) {
            return Err(AgentError("casting this spell is prohibited".into()));
        }
        if prohibitions.is_empty() || self.free_cast_offered(player, object, cast) {
            return Ok(());
        }
        self.check_cast_prohibitions(player, object, cast, prohibitions)
    }

    /// CR 601.2b — choose the free cast before announcing X (or a replicate
    /// count), then choose other costs before modes and targets.
    pub(super) fn begin_cast(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
    ) -> Result<(), AgentError> {
        if self.nonmana_priority_locked(player) {
            return Err(AgentError("casting this spell is prohibited".into()));
        }
        self.check_cast_start(
            player,
            object,
            &cast,
            &self.layer_board().play_rules[player.0].cast_prohibitions,
        )?;
        self.announce(Announcement::Spell, |game| {
            let (object, cast) = game.announce_spell_on_stack(player, object, cast)?;
            match game.settle_free_cast_choice(player, object, cast.clone()) {
                Some(fixed) => game.after_free_cast_choice(player, object, fixed),
                None => {
                    game.pending_choice = Some(PendingChoice::FreeCastChoice {
                        player,
                        object,
                        cast,
                    });
                    Ok(())
                }
            }
        })
    }

    pub(crate) fn free_cast_choice_action(
        &mut self,
        player: PlayerId,
        use_free: bool,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::FreeCastChoice {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no free cast choice is pending".into()));
        };
        if chooser != player {
            return Err(AgentError("wrong player for free cast choice".into()));
        }
        let cast = cast.clone();
        self.pending_choice = None;
        let chosen = if use_free {
            cast.without_mana_cost().ok_or_else(|| {
                AgentError("free cast conflicts with the chosen alternative".into())
            })?
        } else {
            cast
        };
        self.after_free_cast_choice(player, object, chosen)
    }

    fn after_free_cast_choice(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
    ) -> Result<(), AgentError> {
        if self.cast_needs_x_before_costs(object, &cast)
            && !self.alternatives_before_x(object, &cast)
        {
            self.pending_choice = Some(PendingChoice::AnnounceX {
                player,
                object,
                cast,
            });
            return Ok(());
        }
        self.begin_cast_cost_choice(player, object, cast, CastChoiceStep::Alternative(0))
    }

    /// CR 601.2a. Later choices name the stack object, while permissions and
    /// exile links still name the appearance it left.
    pub(crate) fn announce_spell_on_stack(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
    ) -> Result<(ObjectId, CastChoices), AgentError> {
        let appearance = self
            .latest_appearance(object)
            .ok_or_else(|| AgentError("stale cast source".into()))?;
        let prepared_source = self.preparation_source(object);
        let cast = CastChoices {
            // The third aftermath ability applies even when another effect
            // gave the permission to cast this half (CR 702.127a).
            leave_stack: if cast
                .spell(&self.state[object])
                .keywords
                .has(Keyword::Aftermath)
            {
                LeaveStack::Exile
            } else {
                cast.leave_stack
            },
            origin: Some(CastOrigin {
                object,
                zone: self.casting_zone(object),
                prepared_source,
            }),
            from_prepared: prepared_source.is_some(),
            ..cast
        };
        let spell = self
            .push_spell_to_stack(appearance, player, TargetAnswers::default(), &cast)
            .ok_or_else(|| AgentError("spell did not move to the stack".into()))?;
        Ok((spell.into_id(), cast))
    }

    /// Announcement and read-only explanation use the selected casting cost,
    /// including a fixed zone permission that can replace a printed X.
    pub(crate) fn cast_needs_x_before_costs(&self, object: ObjectId, cast: &CastChoices) -> bool {
        let card = cast.spell(&self.state[object]);
        let printed_x = card.mana_cost.as_ref().is_some_and(|cost| cost.x > 0);
        let selected_x = if cast.alternative.is_none() {
            printed_x
        } else {
            self.casting_mana_cost(object, cast)
                .is_some_and(|cost| cost.x > 0)
                || self
                    .chosen_alternative(object, cast)
                    .is_some_and(|cost| cost.exile_from_hand_mana_value_x().is_some())
        };
        if selected_x {
            return true;
        }
        // CR 107.3a/b: additional X applies to a free cast when the printed
        // cost has no X; a replaced printed X is zero. Replicate announces
        // its count at the same boundary (CR 702.56a).
        if printed_x {
            return card.replicate().is_some();
        }
        card.payment_costs().any(PaymentCost::announces_x)
            || self
                .cast_play_permission(object, cast)
                .is_some_and(|permission| {
                    permission
                        .terms()
                        .additional_costs
                        .iter()
                        .any(PaymentCost::announces_x)
                })
            || card.replicate().is_some()
    }

    /// Whether the alternative costs open to this cast are settled before X:
    /// none of them announces X, so choosing one fixes X at zero.
    fn alternatives_before_x(&self, object: ObjectId, cast: &CastChoices) -> bool {
        cast.alternative.is_none()
            && self.cast_needs_x_before_costs(object, cast)
            && self
                .alternative_costs(object, cast)
                .iter()
                // Exiling a card for X is chosen with the alternative itself,
                // so X follows it (CR 601.2b, 107.3c).
                .all(|cost| !cost.announces_x() || cost.exile_from_hand_mana_value_x().is_some())
    }

    fn cast_needs_x_after_costs(&self, object: ObjectId, cast: &CastChoices) -> bool {
        if cast.announced_costs.is_empty() {
            return false;
        }
        let spell = cast.spell(&self.state[object]);
        // A printed X (including one waived to zero) or mandatory X already binds all costs.
        cast.announced_costs.has_announced_x(spell)
            && spell.mana_cost.as_ref().is_none_or(|cost| cost.x == 0)
            && !self.cast_needs_x_before_costs(object, cast)
    }

    /// Whether `player` can pay the total cost of `card` with `cast`'s
    /// choices, waterbending any part that allows it.
    pub(crate) fn can_pay_cast(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> bool {
        self.can_pay_cast_with_targets(player, object, cast, None)
    }

    /// [`Game::can_pay_cast`] once `targets` are chosen (`None` before).
    pub(super) fn can_pay_cast_with_targets(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> bool {
        self.payable_spell_cost(player, object, cast, targets)
            .is_some()
    }

    pub(crate) fn with_additional_count(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        slot: usize,
        count: u8,
    ) -> CastChoices {
        let cost = &cast.spell(&self.state[object]).additional_costs[slot];
        let mut choice = cast.clone();
        choice.count_announced = true;
        choice.announced_costs.record_additional(slot, cost, count);
        choice
    }

    // A sole printed sacrifice repeats the same predicate on an unchanged
    // board. Share its candidates only while probing. Actual payment still
    // owes one component per announcement (including its reservation order).
    fn additional_count_bounds(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        slot: usize,
        cost: &PaymentCost,
    ) -> Option<AdditionalCountBounds> {
        let mut shared = None;
        let count = match cost {
            PaymentCost::ExileFromHand(predicate) => self
                .hand_exile_objects(player, Some(object), predicate)
                .count(),
            PaymentCost::Sacrifice(cost) => {
                let candidates = self.cost_candidates(
                    player,
                    How::Sacrificed,
                    &cost.predicate,
                    Asker::Source(object),
                );
                if !cost.another
                    && !cost.attached_to_source
                    && cost.count == 1
                    && cast.additional_cost.is_none()
                    && self
                        .spell_cost_branches(
                            object,
                            &self.with_additional_count(object, cast, slot, 0),
                        )
                        .is_empty()
                {
                    let candidates: Vec<_> = candidates.collect();
                    let count = candidates.len();
                    shared = Some(candidates);
                    count
                } else {
                    candidates.count()
                }
            }
            _ => return None,
        };
        Some(AdditionalCountBounds {
            max: u8::try_from(count).unwrap_or(u8::MAX),
            // A lone hand exile reduces the price without competing for
            // cards with other costs or sacrificing a mana source.
            only_reduces_mana: matches!(cost, PaymentCost::ExileFromHand(_))
                && cast.alternative.is_none()
                && cast.spell(&self.state[object]).additional_costs.len() == 1
                && !self.has_hand_mana(player, object),
            sacrifices: shared,
        })
    }

    pub(super) fn additional_count_options(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        slot: usize,
    ) -> Vec<u8> {
        let spell = cast.spell(&self.state[object]);
        let choice = |n| self.with_additional_count(object, cast, slot, n);
        match spell.additional_costs.get(slot) {
            Some(AdditionalCost::Multikicker(_) | AdditionalCost::Squad(_)) => {}
            Some(AdditionalCost::AnyNumber(cost)) => {
                let Some(bounds) = self.additional_count_bounds(player, object, cast, slot, cost)
                else {
                    return vec![];
                };
                let max = bounds.max;
                let payable = |&n: &u8| {
                    self.probe_spell_cost(player, object, &choice(n), None, bounds.reservation(n))
                        .is_some()
                };
                if !bounds.only_reduces_mana {
                    return (0..=max).filter(payable).collect();
                }
                let mut counts: Vec<_> = (0..=max).collect();
                let first = counts.partition_point(|n| !payable(n));
                counts.drain(..first);
                return counts;
            }
            _ => return vec![],
        }
        let payable = |n| {
            self.payable_cast_branch(player, object, &choice(n))
                .is_some()
        };
        if !payable(0) {
            return vec![];
        }
        // Each payment adds to the same total. Bracket the last payable
        // count before bisecting so small mana pools need only a few probes.
        let mut low = 0;
        let mut high = 1u8;
        while payable(high) {
            low = high;
            if high == u8::MAX {
                break;
            }
            high = high.saturating_mul(2);
        }
        while high - low > 1 {
            let mid = low.midpoint(high);
            if payable(mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
        (0..=low).collect()
    }

    pub(super) fn announce_additional_count_action(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::AnnounceAdditionalCount {
            player: chooser,
            object,
            ref cast,
            slot,
        }) = self.pending_choice
        else {
            return Err(AgentError("no additional count pending".into()));
        };
        let count =
            u8::try_from(mode).map_err(|_| AgentError("additional count too large".into()))?;
        if player != chooser
            || !self
                .additional_count_options(player, object, cast, slot)
                .contains(&count)
        {
            return Err(AgentError("illegal additional count".into()));
        }
        let choice = self.with_additional_count(object, cast, slot, count);
        self.pending_choice = None;
        self.begin_mode_selection(player, object, choice)
    }

    /// CR 601.2a precedes modes, targets, pricing and mana abilities. Keep
    /// the fork and its stack identity together for the entire payment plan.
    pub(super) fn fork_for_cast(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        fork: impl FnOnce(&Self) -> Self,
    ) -> Result<Option<(Self, ObjectId, CastChoices)>, AgentError> {
        if cast.origin.is_some() || !self.cast_move_observed(player, object) {
            return Ok(None);
        }
        let mut game = fork(self);
        let (spell, cast) = game.announce_spell_on_stack(player, object, cast.clone())?;
        Ok(Some((game, spell, cast)))
    }

    pub(super) fn announced_cast<T>(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        probe: impl FnOnce(&Game, ObjectId, &CastChoices) -> Option<T>,
    ) -> Option<T> {
        match self
            .fork_for_cast(player, object, cast, Self::fork_unobserved)
            .ok()?
        {
            Some((game, spell, cast)) => probe(&game, spell, &cast),
            None => probe(self, object, cast),
        }
    }

    fn cast_move_observed(&self, player: PlayerId, object: ObjectId) -> bool {
        let from = self.state.zones.zone_of(object);
        if from == Some(ZoneType::Stack) {
            return false;
        }
        let changes = FactMask::zone_move(from, ZoneType::Stack) | FactMask::STACK;
        from == Some(ZoneType::Battlefield)
            || self.with_layer_board(|board| {
                (board.reads.facts | board.arithmetic.reads.facts).has(changes)
                    || from.is_some_and(|zone| {
                        self.spell_cost_reads_cast_move(
                            player,
                            object,
                            zone,
                            &board.play_rules[player.0],
                        )
                    })
            })
    }

    pub(super) fn payable_spell_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> Option<ManaCost> {
        self.announced_cast(player, object, cast, |game, spell, cast| {
            game.probe_spell_cost(player, spell, cast, targets, None)
        })
    }

    /// The caller has already accounted for the move to the stack. Reuse
    /// that position across additional counts, sacrifices and taps.
    fn probe_spell_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
        sacrifices: Option<(&[PermanentId], usize)>,
    ) -> Option<ManaCost> {
        if !cast.count_announced {
            let spell = cast.spell(&self.state[object]);
            if let Some((slot, AdditionalCost::AnyNumber(cost))) = spell.counted_additional_cost() {
                let bounds = self.additional_count_bounds(player, object, cast, slot, cost)?;
                let min = if bounds.only_reduces_mana {
                    bounds.max
                } else {
                    0
                };
                return (min..=bounds.max).rev().find_map(|n| {
                    self.probe_spell_cost(
                        player,
                        object,
                        &self.with_additional_count(object, cast, slot, n),
                        targets,
                        bounds.reservation(n),
                    )
                });
            }
        }
        let cost = self.probe_cost_branches(player, object, cast, targets, sacrifices);
        debug_assert!(
            cast.origin.is_some()
                || sacrifices.is_some()
                || self.state.zones.zone_of(object) == Some(ZoneType::Stack)
                || self.cast_move_preserves_cost(player, object, cast, targets, cost.as_ref()),
            "untracked cast move changed the cost of {}",
            self.state[object].name
        );
        cost
    }

    fn probe_cost_branches(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
        sacrifices: Option<(&[PermanentId], usize)>,
    ) -> Option<ManaCost> {
        if cast.harmonize.is_unchosen() && self.cast_harmonizes(object, cast) {
            return self.payable_harmonize_cost(player, object, cast, targets);
        }
        // CR 702.119a: try each legal sacrifice until one leaves a payable cost.
        if cast.emerge.is_none() {
            if let Some(from) = self.cast_emerge_from(object, cast) {
                return self
                    .emerge_candidates(player, object, &from)
                    .find_map(|permanent| {
                        let sacrificing = CastChoices {
                            emerge: Some(permanent),
                            ..cast.clone()
                        };
                        self.probe_spell_cost(player, object, &sacrificing, targets, None)
                    });
            }
        }
        if cast.priced_modes == 0 {
            if let Some(rule) = cast
                .spell(&self.state[object])
                .spell_modes()
                .filter(|rule| rule.has_mode_costs())
            {
                // CR 702.120a, 702.172a, 702.183a require at least one
                // priced mode with legal targets and a payable total.
                return (0..rule.modes.len())
                    .find_map(|mode| self.payable_mode_cost(player, object, cast, mode, targets));
            }
        }
        if let Some((ids, count @ 1..)) = sacrifices {
            return self.payable_spell_branch(
                player,
                object,
                cast,
                targets,
                SpellPaymentProbe::Sacrifices(ids, count),
            );
        }

        let branches = self.spell_cost_branches_targeting(object, cast, targets);
        let payable = |choice: &CastChoices, extra: &[CostComponent]| {
            self.payable_spell_branch(
                player,
                object,
                choice,
                targets,
                SpellPaymentProbe::Parts(extra),
            )
        };
        if cast.additional_cost.is_none() && branches.len() > 1 {
            return branches.iter().enumerate().find_map(|(index, extra)| {
                let choice = CastChoices {
                    additional_cost: Some(index),
                    ..cast.clone()
                };
                payable(&choice, extra)
            });
        }
        let extra = branches.get(cast.additional_cost.unwrap_or(0));
        payable(cast, extra.map_or(&[], Vec::as_slice))
    }

    /// Independent check of the in-place probe against an actual announcement.
    fn cast_move_preserves_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
        before: Option<&ManaCost>,
    ) -> bool {
        let mut announced = self.fork_unobserved();
        let mut after = announced
            .announce_spell_on_stack(player, object, cast.clone())
            .ok()
            .and_then(|(spell, cast)| {
                announced.probe_spell_cost(player, spell, &cast, targets, None)
            });
        // Layered subtypes can allocate identical spell characteristics twice.
        // Normalize their snapshot identity before comparing the entire cost.
        match (
            before.map(|cost| &cost.purpose),
            after.as_mut().map(|cost| &mut cost.purpose),
        ) {
            (
                Some(SpendingContext::Cast { spell: before, .. }),
                Some(SpendingContext::Cast { spell: after, .. }),
            ) if before.0 == after.0 => *after = before.clone(),
            _ => {}
        }
        before == after.as_ref()
    }

    /// The first payable cost of a harmonize cast whose tap is unannounced:
    /// without a tap, then tapping each creature in turn.
    fn payable_harmonize_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> Option<ManaCost> {
        let tapping = |harmonize| {
            let tapped = CastChoices {
                harmonize,
                ..cast.clone()
            };
            self.probe_spell_cost(player, object, &tapped, targets, None)
        };
        let with_tap = || {
            let creatures = self.harmonize_creatures(player, object, cast);
            let first = |creature: &HarmonizeCreature| {
                creature
                    .like
                    .is_none()
                    .then(|| tapping(HarmonizeTap::Creature(creature.object)))
                    .flatten()
            };
            // No tap can pay for more than the strongest creature's does,
            // when that one gives up no mana.
            let strongest = creatures.iter().max_by_key(|creature| creature.reduction)?;
            if strongest.free && tapping(HarmonizeTap::Creature(strongest.object)).is_none() {
                debug_assert!(creatures.iter().all(|creature| first(creature).is_none()));
                return None;
            }
            creatures.iter().find_map(first)
        };
        tapping(HarmonizeTap::Declined).or_else(with_tap)
    }

    /// The total with `mode`'s cost added to those already chosen.
    fn payable_mode_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        mode: usize,
        targets: Option<&[Target]>,
    ) -> Option<ManaCost> {
        if targets.is_none() && !self.mode_has_targets(player, object, cast, mode) {
            return None;
        }
        let added = CastChoices {
            priced_modes: cast.priced_modes | mode_bit(mode),
            ..cast.clone()
        };
        self.payable_spell_cost(player, object, &added, targets)
    }

    /// Spell-local and one-shot modifiers need not appear in the board's reads.
    fn spell_cost_reads_cast_move(
        &self,
        player: PlayerId,
        object: ObjectId,
        from: ZoneType,
        rules: &PlayerPlayRules,
    ) -> bool {
        if rules
            .spell_cost_modifiers
            .iter()
            .chain(rules.target_life_costs.values().flatten())
            .any(|source| source.modifier.reads_cast_move(from))
        {
            return true;
        }
        if self.functioning_object_statics(object).any(|ability| {
            matches!(ability, StaticAbility::CostModification(modifier) if modifier.reads_cast_move(from))
        }) {
            return true;
        }
        let effects = &self.state.effects;
        effects.has_spell_costs(player)
            && effects.has_spell_cost(player, SpellCostRecord::ReadsCastMove)
            && self
                .player_spell_modifiers(player)
                .any(|(_, modifier)| modifier.reads_cast_move(from))
    }

    /// [`Game::payable_spell_cost`] for `cast` with its selected additional
    /// cost branch `extra`.
    fn payable_spell_branch(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
        probe: SpellPaymentProbe<'_>,
    ) -> Option<ManaCost> {
        let extra = probe.parts();
        let face = cast.spell(&self.state[object]);
        // The joint payment check can use a card this spell discards to forage.
        let separate_costs = extra
            .iter()
            .filter(|part| !matches!(part, CostComponent::Forage { .. }));
        if !self.nonmana_parts_payable_as(
            player,
            object,
            separate_costs,
            Some(object),
            Asker::PendingSpell(face),
        ) {
            return None;
        }
        let life = extra
            .iter()
            .map(|part| match part {
                CostComponent::Life(life) => *life,
                _ => 0,
            })
            .sum::<u32>()
            .saturating_add(self.effective_spell_life_cost(player, object, cast, targets));
        let cost = self.unpriced_spell_cost_with(player, object, cast, extra)?;
        // CR 702.194a: the creatures tapped for teamwork no longer make
        // mana, so the mana is checked on every board a teamwork payment can
        // leave.
        let teamwork = extra.iter().find_map(|part| match part {
            CostComponent::TapPower {
                power,
                toward: Toward::Teamwork,
                ..
            } => Some(i64::from(*power)),
            _ => None,
        });
        if let Some(power) = teamwork {
            let available: i64 = self
                .untapped_creature_powers(player, None, Toward::Teamwork)
                .map(|(_, power)| power.max(0))
                .sum();
            if available < power {
                return None;
            }
        }
        let payable = |announced| {
            let priced = self.price_spell_cost(player, object, cast, targets, announced);
            let paid = match teamwork {
                Some(power) => {
                    let source = self.spell_help_source(object, cast, &priced);
                    let model = PaymentModel::for_teamwork(self, player, source);
                    let mut test = |taps: &[PermanentId]| {
                        self.with_teamwork_tapped(taps)
                            .can_pay_priced_spell(player, object, cast, &priced, life, probe)
                    };
                    self.any_teamwork_taps(
                        &self.teamwork_sources(&model, source.live(self, player).waterbend > 0),
                        player,
                        power,
                        &[],
                        &mut test,
                    )
                }
                None => self.can_pay_priced_spell(player, object, cast, &priced, life, probe),
            };
            paid.then_some(priced)
        };
        let hybrid = cast.hybrid.unwrap_or_default();
        let announce_pairs = self.price_depends_on_hybrid_colors(player, object, cast, &cost);
        if cost.hybrid_options(0, announce_pairs).is_none() {
            payable(cost)
        } else {
            find_payable_hybrid(&cost, announce_pairs, hybrid, &mut HashSet::new(), &payable)
        }
    }

    pub(super) fn with_teamwork_tapped(&self, taps: &[PermanentId]) -> Game {
        let mut board = self.clone();
        for &id in taps {
            board.state.tap(id);
        }
        board
    }

    /// Visit completing tap sets. Use free power first, then try the fewest
    /// creatures of each mana profile that can cover the remaining power.
    pub(super) fn any_teamwork_taps(
        &self,
        sources: &TeamworkSources<'_>,
        player: PlayerId,
        owed: i64,
        tapped: &[PermanentId],
        test: &mut dyn FnMut(&[PermanentId]) -> bool,
    ) -> bool {
        if owed <= 0 {
            return test(tapped);
        }
        let mut taps = tapped.to_vec();
        let mut owed = owed;
        let (kinds, mut plain) = self.split_teamwork_taps(sources, player, tapped);
        plain.sort_by_key(|(_, power)| std::cmp::Reverse(*power));
        for (id, power) in plain {
            if owed <= 0 {
                break;
            }
            taps.push(id);
            owed -= power;
        }
        Self::search_mana_taps(&kinds, 0, owed, &mut taps, test)
    }

    fn search_mana_taps(
        kinds: &[(i64, Vec<PermanentId>)],
        next: usize,
        owed: i64,
        taps: &mut Vec<PermanentId>,
        test: &mut dyn FnMut(&[PermanentId]) -> bool,
    ) -> bool {
        if owed <= 0 {
            return test(taps);
        }
        let Some((power, ids)) = kinds.get(next) else {
            return false;
        };
        let base = taps.len();
        let mut found = false;
        for count in 0..=ids.len() {
            if count > 0 {
                taps.push(ids[count - 1]);
            }
            let left = owed - *power * count as i64;
            if Self::search_mana_taps(kinds, next + 1, left, taps, test) {
                found = true;
                break;
            }
            if left <= 0 {
                break;
            }
        }
        taps.truncate(base);
        found
    }

    fn can_pay_priced_spell(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        cost: &ManaCost,
        life: u32,
        probe: SpellPaymentProbe<'_>,
    ) -> bool {
        let extra = probe.parts();
        // CR 601.2a: the spell cannot exile itself, so the card types it
        // needs come from the other cards in the graveyard.
        if let Some((predicate, min_types)) = extra.iter().find_map(|component| match component {
            CostComponent::ExileFromGraveyardCardTypes {
                predicate,
                min_types,
                ..
            } => Some((predicate, *min_types)),
            _ => None,
        }) {
            if !self.graveyard_has_card_types(player, object, predicate, min_types) {
                return false;
            }
        }
        let source = self.spell_help_source(object, cast, cost);
        let help = source.live(self, player);
        let pool = self.pooled_mana(player);
        let tapped_return = TappedReturn::owed(extra, Some(object), |_, toward| {
            self.granted_beam_source(object, cast, toward)
        });
        let graveyard = extra.iter().find_map(|component| match component {
            CostComponent::ExileFromGraveyard {
                predicate,
                remaining,
            } => Some(GraveyardExile::count(
                predicate.clone(),
                *remaining,
                Some(object),
                Some(object),
            )),
            CostComponent::CollectEvidence { .. } => Some(GraveyardExile::evidence(
                CostComponent::evidence_needed(extra)?,
                Some(object),
                Some(object),
            )),
            _ => None,
        });
        // CR 702.180b: the creature tapped to harmonize can't also make mana.
        let harmonizer = cast
            .harmonize
            .creature()
            .and_then(|creature| self.state.permanent_of(creature));
        // CR 702.119a: the permanent chosen to emerge is sacrificed at CR
        // 601.2h, after mana abilities (CR 601.2g) may have tapped it.
        let emerged = cast
            .emerge
            .and_then(|permanent| self.state.permanent_of(permanent));
        // A permanent tapped as a cost (conspire or a printed tap) can't also
        // tap for the mana.
        let taps = extra.iter().find_map(|component| match component {
            CostComponent::Tap(cost, Toward::Conspire | Toward::Printed) => Some((
                self.cost_candidates(player, How::Tapped, &cost.predicate, Asker::Source(object))
                    .filter(|&id| !self.live_permanent(id).tapped && Some(id) != harmonizer)
                    .collect::<Vec<_>>(),
                cost.count,
            )),
            _ => None,
        });
        // CR 601.2g-h: mana abilities are activated before any cost is paid,
        // so they read the graveyard as it is. The costs are then paid in any
        // order, so each card a discard or sacrifice puts into the graveyard
        // is one more card delve may exile (CR 702.66a): it pays {1} of the
        // generic part and nothing else.
        let payable = |game: &Game,
                       arrivals: usize,
                       reserved_food: Option<PermanentId>,
                       sacrifice: Option<(&[PermanentId], usize, bool)>| {
            let cost = help.cost_after_arrivals(cost, arrivals);
            game.payable_with_help_and_life(
                player,
                &pool,
                &cost,
                source,
                CostPermissionContext::from_help(help)
                    .with_reserved_tap(harmonizer)
                    .with_reserved_departure(emerged.or(reserved_food)),
                life.into(),
                game.spell_hand_mana(
                    player,
                    object,
                    Asker::PendingSpell(cast.spell(&game.state[object])),
                    extra,
                ),
                sacrifice,
                graveyard.clone().map(|mut cost| {
                    // Each discarded card is one more the cost may exile.
                    if let GraveyardExileNeed::Count { count, .. } = &mut cost.need {
                        *count = count.saturating_sub(u8::try_from(arrivals).unwrap_or(u8::MAX));
                    }
                    cost
                }),
                tapped_return.clone(),
                taps.as_ref()
                    .map(|(candidates, count)| (candidates.as_slice(), *count)),
            )
        };
        if let SpellPaymentProbe::Sacrifices(ids, count) = probe {
            return count <= ids.len() && payable(self, 0, None, Some((ids, count, false)));
        }
        let discards = extra
            .iter()
            .filter(|part| {
                matches!(
                    part,
                    CostComponent::Discard | CostComponent::DiscardMatching(_)
                )
            })
            .count();
        let forage = extra
            .iter()
            .any(|part| matches!(part, CostComponent::Forage { .. }));
        let discarded = if discards > 0
            && (help.delve.is_some()
                || forage
                || matches!(
                    graveyard.as_ref().map(|g| &g.need),
                    Some(GraveyardExileNeed::Count { .. })
                )) {
            self.discard_candidates(player, Some(object))
                .filter(|card| {
                    // Each discard slot takes its own card, so a card counts
                    // when some slot accepts it.
                    extra.iter().any(|part| match part {
                        CostComponent::Discard => true,
                        CostComponent::DiscardMatching(predicate) => self.object_matches_predicate(
                            *card,
                            predicate,
                            Asker::PendingSpell(cast.spell(&self.state[object])),
                        ),
                        _ => false,
                    })
                })
                .filter(|card| self.joins_graveyard_unreplaced(player, *card, ZoneType::Hand))
                .take(discards)
                .count()
        } else {
            0
        };
        let sacrifice = extra.iter().find_map(|part| match part {
            CostComponent::Sacrifice(cost, toward) => Some((How::Sacrificed, cost, *toward)),
            CostComponent::ReturnToHand(cost, toward) if !cost.predicate.requires_tapped() => {
                Some((How::Returned, cost, *toward))
            }
            _ => None,
        });
        let forage_by_exile = |sacrifice: Option<(&[PermanentId], usize, bool)>| {
            self.forage_by_exile_payable(
                player,
                object,
                discarded,
                help.delve.is_some() || graveyard.is_some(),
                |game, arrivals| payable(game, arrivals, None, sacrifice),
            )
        };
        let (how, sacrifice, toward, asker) = if let Some((how, cost, toward)) = sacrifice {
            (how, cost, toward, Asker::Source(object))
        } else if let Some(what) = extra.iter().find_map(|part| match part {
            CostComponent::Exile { what, .. } => Some(what),
            _ => None,
        }) {
            // CR 601.2g-h: reserve the chosen permanent against sacrifice, not taps.
            let frame = self.cost_frame(player, Some(object));
            let choices: Vec<_> = self
                .select(what, &frame)
                .into_iter()
                .filter_map(|id| self.state.permanent_of(id))
                .collect();
            return payable(self, discarded, None, Some((&choices, 1, false)));
        } else if forage {
            if forage_by_exile(None) {
                return true;
            }
            (How::Sacrificed, &*FORAGE_FOOD, Toward::Forage, Asker::Rules)
        } else {
            return payable(self, discarded, None, None);
        };
        // CR 601.2h: an announced count repeats the sacrifice, and every
        // repeat is a distinct permanent that cannot also make mana.
        let owed = extra
            .iter()
            .filter_map(|part| match part {
                CostComponent::Sacrifice(cost, part_toward)
                    if how == How::Sacrificed
                        && *part_toward == toward
                        && cost.predicate == sacrifice.predicate =>
                {
                    Some(cost.count)
                }
                _ => None,
            })
            .sum::<usize>()
            .max(sacrifice.count);
        let granter = self.granted_beam_source(object, cast, toward);
        let mut candidates =
            self.component_candidates(player, how, sacrifice, toward, asker, granter);
        if forage && toward != Toward::Forage {
            // CR 601.2h: a sacrifice or return the spell has of its own is paid
            // beside forage, and one Food can't pay both.
            let candidates: Vec<_> = candidates.collect();
            if forage_by_exile(Some((&candidates, owed, sacrifice.distinct_names))) {
                return true;
            }
            return self
                .forage_food_candidates(player, Asker::Rules)
                .any(|food| {
                    let rest: Vec<_> = candidates
                        .iter()
                        .copied()
                        .filter(|permanent| *permanent != food)
                        .collect();
                    payable(
                        self,
                        discarded,
                        Some(food),
                        Some((&rest, owed, sacrifice.distinct_names)),
                    )
                });
        }
        if granter.is_some() && owed == 1 && pool.can_pay(cost) {
            // One payable return proves the cast can be offered. Payment itself
            // still enumerates every choice, including mana-producing creatures.
            let Some(first) = candidates.next() else {
                return false;
            };
            if payable(
                self,
                discarded,
                None,
                Some((&[first], 1, sacrifice.distinct_names)),
            ) {
                return true;
            }
        }
        let candidates: Vec<_> = candidates.collect();
        payable(
            self,
            discarded,
            None,
            Some((&candidates, owed, sacrifice.distinct_names)),
        )
    }

    /// Whether `player` can forage for `spell` by exiling three graveyard
    /// cards and still pay the rest. `discarded` cards a discard cost puts
    /// into the graveyard can be among the three. Price delve and other graveyard
    /// costs on a fork without the exiled cards.
    fn forage_by_exile_payable(
        &self,
        player: PlayerId,
        spell: ObjectId,
        discarded: usize,
        uses_graveyard: bool,
        payable: impl FnOnce(&Game, usize) -> bool,
    ) -> bool {
        let needed = usize::from(FORAGE_CARDS);
        let from_graveyard = needed.saturating_sub(discarded);
        let payers = self.graveyard_payers(player, spell).take(from_graveyard);
        if from_graveyard == 0 || !uses_graveyard {
            return payers.count() == from_graveyard
                && payable(self, discarded.saturating_sub(needed));
        }
        let cards: smallvec::SmallVec<[_; FORAGE_CARDS as usize]> = payers.collect();
        if cards.len() < from_graveyard {
            return false;
        }
        let mut fork = self.clone();
        for card in cards {
            if let Some(appearance) = fork.latest_appearance(card) {
                let _ = fork.move_appearance(appearance, ZoneType::Exile);
            }
        }
        payable(&fork, 0)
    }

    /// CR 601.3a allows proposing an X spell if any legal announcement is permitted.
    pub(super) fn check_cast_prohibitions(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        prohibitions: &[CastProhibition],
    ) -> Result<(), AgentError> {
        if self.cast_needs_x_before_costs(object, cast) {
            if self
                .legal_x_values(player, object, cast, XAnnouncements::Scan(0..=u8::MAX))
                .next()
                .is_none()
            {
                return Err(AgentError("no legal value of X".into()));
            }
        } else if cast.prohibited_by(self, object, prohibitions) {
            return Err(AgentError("the spell can't be cast".into()));
        }
        Ok(())
    }

    fn x_target_clauses<'a>(
        &'a self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<TargetClauses<'a>> {
        let spell = cast.spell(&self.state[object]);
        if spell.spell_modes().is_some() {
            return None;
        }
        let clauses = candidate_clauses(spell, &[], &cast.announced_costs);
        clauses
            .iter()
            .any(|clause| clause.mana_value_depends_on_x())
            .then_some(clauses)
    }

    /// The distinct mana values of the cards `player` may exile from hand to
    /// pay for `object` (CR 107.3c), ascending.
    fn hand_exile_mana_values(
        &self,
        player: PlayerId,
        object: ObjectId,
        predicate: &CardPredicate,
    ) -> Vec<u8> {
        let mut values: Vec<u8> = self
            .hand_exile_objects(player, Some(object), predicate)
            .map(|card| self.object_mana_value(card))
            .collect();
        values.sort_unstable();
        values.dedup();
        values
    }

    /// A lone hand exile can pay its maximum reduction at every X. Count
    /// once only when neither announcing X nor moving to the stack can
    /// change eligibility, and no other payment can claim the same cards.
    fn independent_hand_exiles(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<u8> {
        let spell = cast.spell(&self.state[object]);
        let [AdditionalCost::AnyNumber(cost @ PaymentCost::ExileFromHand(predicate))] =
            spell.additional_costs.as_slice()
        else {
            return None;
        };
        if cast.count_announced
            || !cast.announced_costs.is_empty()
            || cast.additional_cost.is_some()
            || cast.alternative.is_some()
            || cast.route.is_some()
            || spell.spell_modes().is_some()
            || !predicate.only_types_subtypes_and_colors()
            || (cast.origin.is_none() && self.cast_move_observed(player, object))
        {
            return None;
        }
        self.additional_count_bounds(player, object, cast, 0, cost)
            .filter(|bounds| bounds.only_reduces_mana)
            .map(|bounds| bounds.max)
    }

    /// Legal announcements within the requested range. Cast prohibitions can
    /// leave gaps among the payable values, and so can mana restricted to
    /// large mana values.
    pub(super) fn legal_x_values<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        cast: &'a CastChoices,
        request: XAnnouncements,
    ) -> impl Iterator<Item = u8> + 'a {
        // "X targets" (CR 601.2c): every exact-X clause must have X candidates.
        let spell = cast.spell(&self.state[object]);
        let target_limit = spell
            .target_requirements()
            .iter()
            .filter(|requirement| requirement.exact_x())
            .map(|requirement| {
                self.legal_spell_targets(player, object, spell, requirement)
                    .count()
            })
            .min()
            .unwrap_or(usize::MAX);
        let exiles = self.independent_hand_exiles(player, object, cast);
        let payable = move |x| {
            let announced = self.announced(object, cast.clone(), x);
            let Some(count) = exiles else {
                return self.can_pay_cast(player, object, &announced);
            };
            // Keep the count for pricing, but the hand already proved payable.
            let counted = self.with_additional_count(object, &announced, 0, count);
            let cost = self.payable_spell_branch(
                player,
                object,
                &counted,
                None,
                SpellPaymentProbe::Parts(&[]),
            );
            debug_assert_eq!(
                cost,
                self.payable_spell_cost(player, object, &announced, None)
            );
            cost.is_some()
        };
        // "X can't be greater than ..." (CR 107.3a).
        let cost_limit = spell
            .payment_costs()
            .filter_map(|cost| match cost {
                PaymentCost::SacrificeX(cost) => Some(
                    self.cost_candidates(
                        player,
                        How::Sacrificed,
                        &cost.predicate,
                        Asker::Source(object),
                    )
                    .count(),
                ),
                PaymentCost::BlightX { max } => {
                    let frame = self.cost_frame(player, Some(object));
                    Some(self.effect_value(max, &frame).max(0) as usize)
                }
                _ => None,
            })
            .min()
            .unwrap_or(usize::MAX);
        // CR 202.3e, 601.2b: permission to cast a spell of limited mana
        // value uses its announced X once it is on the stack.
        let permission = self.cast_play_permission(object, cast);
        let floor = permission
            .as_ref()
            .and_then(|p| p.terms().predicate.min_mana_value());
        let ceiling = permission.as_ref().and_then(|permission| {
            let limit = permission.terms().max_mana_value.as_ref()?;
            let controller = match permission {
                PlayPermission::Static(entry) => entry.controller,
                _ => player,
            };
            Some(self.play_limit(limit, controller))
        });
        let permission_allows = move |x| {
            if floor.is_none() && ceiling.is_none() {
                return true;
            }
            let announced = self.announced(object, cast.clone(), x);
            let value = announced.mana_value(&self.state[object], spell);
            floor.is_none_or(|min| value >= min)
                && ceiling.is_none_or(|max| i32::from(value) <= max)
        };
        let limit = u8::try_from(target_limit.min(cost_limit)).unwrap_or(u8::MAX);
        let min = spell.x_min;
        // For casualty X (CR 702.153a), increasing X only removes eligible
        // sacrifices when neither mana value nor another payment depends on X.
        let casualty_only = || {
            let mut payments = cast
                .announced_costs
                .printed_payments(spell)
                .filter(|cost| cost.announces_x());
            matches!(payments.next(), Some(PaymentCost::SacrificePowerX(_)))
                && payments.next().is_none()
                && spell.mana_cost.as_ref().is_none_or(|cost| cost.x == 0)
                && spell.replicate().is_none()
        };
        // CR 107.3c: X is the mana value of the card exiled from hand, so the
        // payable values are the distinct mana values there — gaps included.
        let pitched: Option<Vec<u8>> = self.chosen_alternative(object, cast).and_then(|cost| {
            cost.exile_from_hand_mana_value_x()
                .map(|predicate| self.hand_exile_mana_values(player, object, predicate))
        });
        let gaps = pitched.is_some();
        let (candidates, checked) = match request {
            XAnnouncements::Menu if gaps => (
                min..=pitched
                    .iter()
                    .flatten()
                    .copied()
                    .max()
                    .unwrap_or(0)
                    .min(limit),
                false,
            ),
            XAnnouncements::Menu => {
                let required_x = spell.payment_costs().any(PaymentCost::announces_x);
                if !required_x && !casualty_only() {
                    (min..=limit, false)
                } else if min > limit || !payable(min) {
                    (RangeInclusive::new(1, 0), true)
                } else {
                    let (mut low, mut high) = (min, limit);
                    // Creature power is usually small. Bracket the first failure
                    // before bisecting instead of probing the entire byte range.
                    if !required_x {
                        let mut step = 4u8;
                        while low < high {
                            let probe = low.saturating_add(step).min(high);
                            if !payable(probe) {
                                high = probe - 1;
                                break;
                            }
                            low = probe;
                            step = step.saturating_mul(2);
                        }
                    }
                    while low < high {
                        let mid = low + (high - low).div_ceil(2);
                        if payable(mid) {
                            low = mid;
                        } else {
                            high = mid - 1;
                        }
                    }
                    (min..=low, true)
                }
            }
            XAnnouncements::Scan(range) => {
                (min.max(*range.start())..=limit.min(*range.end()), false)
            }
        };
        // Payability is monotone in X only once the mana value reaches the
        // restriction (CR 106.6): below `reach`, an unpayable X is a gap
        // rather than the end.
        let reach = spell.mana_cost.as_ref().map_or(0, |cost| {
            if cost.x == 0 {
                0
            } else {
                self.restricted_spend_mana_value(player)
                    .saturating_sub(cost.mana_value)
            }
        });
        let board = self.layer_board();
        let targets = self.x_target_clauses(object, cast);
        candidates
            .filter(move |x| pitched.as_ref().is_none_or(|values| values.contains(x)))
            .take_while(move |&x| checked || gaps || x < reach || payable(x))
            // Missing targets can leave gaps below or between legal X values.
            .filter(move |&x| {
                targets.as_ref().is_none_or(|clauses| {
                    let announced = self.announced(object, cast.clone(), x);
                    self.spell_targets_available(player, object, &announced, clauses)
                })
            })
            // `take_while` already probed everything from `reach` up.
            .filter(move |&x| {
                permission_allows(x) && ((!gaps && (checked || x >= reach)) || payable(x))
            })
            .filter(move |&x| {
                let prohibitions = &board.play_rules[player.0].cast_prohibitions;
                prohibitions.is_empty()
                    || !self.announced(object, cast.clone(), x).prohibited_by(
                        self,
                        object,
                        prohibitions,
                    )
            })
    }

    /// `cast` with the announced number `n` recorded where the spell reads
    /// it: a replicate count for a replicate spell, X otherwise.
    fn announced(&self, object: ObjectId, cast: CastChoices, n: u8) -> CastChoices {
        let mut cast = cast;
        if let Some((slot, cost)) = cast
            .spell(&self.state[object])
            .additional_costs
            .iter()
            .enumerate()
            .find(|(_, cost)| matches!(cost, AdditionalCost::Replicate(_)))
        {
            cast.announced_costs.record_additional(slot, cost, n);
        } else {
            cast.x = n;
        }
        cast
    }

    /// Announce X for the pending cast, then continue the pipeline.
    pub(crate) fn announce_x_action(
        &mut self,
        player: PlayerId,
        x: usize,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::AnnounceX {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no X announcement is pending".into()));
        };
        let x = u8::try_from(x).map_err(|_| AgentError("X is too large".into()))?;
        if chooser != player
            || self
                .legal_x_values(player, object, cast, XAnnouncements::Scan(x..=x))
                .next()
                .is_none()
        {
            return Err(AgentError("illegal value of X".into()));
        }
        let cast = cast.clone();
        self.pending_choice = None;
        let settled = cast.alternative.is_some() || self.alternatives_before_x(object, &cast);
        let cast = self.announced(object, cast, x);
        if self.cast_needs_x_after_costs(object, &cast) {
            self.offer_splice(player, object, cast)
        } else if settled {
            self.begin_cast_cost_choice(player, object, cast, CastChoiceStep::Additional(0))
        } else {
            self.begin_cast_cost_choice(player, object, cast, CastChoiceStep::Alternative(0))
        }
    }

    /// CR 601.2b — offer the optional additional cost when the total cost
    /// including it is payable.
    fn begin_cast_cost_choice(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        step: CastChoiceStep,
    ) -> Result<(), AgentError> {
        // CR 601.2b: settle alternatives before announcing X. A replacement
        // without {X} can skip the announcement entirely (CR 107.3b).
        let settled = match step {
            CastChoiceStep::Alternative(start) if self.alternatives_before_x(object, &cast) => {
                match self.settle_alternative_costs(player, object, cast, start) {
                    SettledChoice::Fixed(cast)
                        if !self.cast_needs_x_before_costs(object, &cast) =>
                    {
                        self.settle_additional(player, object, cast, 0)
                    }
                    SettledChoice::Fixed(cast) => {
                        self.pending_choice = Some(PendingChoice::AnnounceX {
                            player,
                            object,
                            cast,
                        });
                        return Ok(());
                    }
                    ask => ask,
                }
            }
            _ => self.settle_cast_cost_choice(player, object, cast, step),
        };
        match settled {
            SettledChoice::Fixed(cast) if self.cast_needs_x_after_costs(object, &cast) => {
                self.pending_choice = Some(PendingChoice::AnnounceX {
                    player,
                    object,
                    cast,
                });
                Ok(())
            }
            SettledChoice::Fixed(fixed) => self.offer_splice(player, object, fixed),
            SettledChoice::Ask { cast, step } => {
                self.pending_choice = Some(PendingChoice::CastCostChoice {
                    player,
                    object,
                    cast,
                    step,
                });
                Ok(())
            }
        }
    }

    pub(crate) fn splice_ability(&self, card: ObjectId) -> Option<(&CardPredicate, &PaymentCost)> {
        self.state[card]
            .statics
            .iter()
            .find_map(|ability| match ability {
                StaticAbility::Splice { onto, cost }
                    if self.static_ability_functions(card, ability) =>
                {
                    Some((onto.as_ref(), cost.as_ref()))
                }
                _ => None,
            })
    }

    pub(super) fn splice_options<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        cast: &'a CastChoices,
    ) -> impl Iterator<Item = (ObjectId, CastChoices)> + 'a {
        self.state
            .zones
            .zone_objects(ZoneType::Hand, player)
            .iter()
            .copied()
            .filter_map(move |card| {
                let (onto, _) = self.splice_ability(card)?;
                if card == object
                    || cast
                        .announced_costs
                        .spliced()
                        .any(|(_, id)| id == Some(card))
                    || !cast.matches_spell(self, object, onto, Asker::Source(card))
                {
                    return None;
                }
                let mut next = cast.clone();
                next.announced_costs.record(AnnouncedCost::Splice {
                    card: self.state[card].definition_id,
                    revealed: Some(card),
                });
                self.payable_cast_branch(player, object, &next)?;
                Some((card, next))
            })
    }

    fn offer_splice(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
    ) -> Result<(), AgentError> {
        if self.splice_options(player, object, &cast).next().is_some() {
            self.pending_choice = Some(PendingChoice::Splice {
                player,
                object,
                cast,
            });
            Ok(())
        } else {
            self.finish_splice(player, object, cast)
        }
    }

    fn finish_splice(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
    ) -> Result<(), AgentError> {
        let cards: Vec<_> = cast
            .announced_costs
            .spliced()
            .filter_map(|(_, id)| id)
            .collect();
        if !cards.is_empty() {
            self.reveal_hand_cards(player, &cards);
        }
        self.begin_mode_selection(player, object, cast)
    }

    pub(super) fn splice_action(
        &mut self,
        player: PlayerId,
        pick: Option<ObjectId>,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::Splice {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no splice choice is pending".into()));
        };
        if chooser != player {
            return Err(AgentError("only the caster may splice".into()));
        }
        let Some(pick) = pick else {
            return self.finish_splice(player, object, cast.clone());
        };
        let (_, next) = self
            .splice_options(player, object, cast)
            .find(|(id, _)| *id == pick)
            .ok_or_else(|| AgentError("illegal splice choice".into()))?;
        self.offer_splice(player, object, next)
    }

    /// Quote the casting cost only when the remaining announcements cannot
    /// change it.
    pub(crate) fn fixed_cast_price(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<ManaCost> {
        self.announced_cast(player, object, cast, |game, object, cast| {
            let cast = game.settle_free_cast_choice(player, object, cast.clone())?;
            if game.cast_needs_x_before_costs(object, &cast) {
                return None;
            }
            let cast =
                game.fixed_cast_cost_choices(player, object, cast, CastChoiceStep::Alternative(0))?;
            let spell = cast.spell(&game.state[object]);
            if (!cast.count_announced && spell.counted_additional_cost().is_some())
                || game.spell_priced_by_targets(object, &cast)
                || game.cast_harmonizes(object, &cast)
                || game.cast_emerge_from(object, &cast).is_some()
                || (cast.priced_modes == 0
                    && spell.spell_modes().is_some_and(Modes::has_mode_costs))
                || game.spell_cost_branches(object, &cast).len() > 1
                || game.hybrid_options(player, object, &cast).is_some()
            {
                return None;
            }
            game.effective_spell_cost(player, object, &cast, None)
        })
    }

    pub(crate) fn fixed_cast_cost_choices(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        step: CastChoiceStep,
    ) -> Option<CastChoices> {
        match self.settle_cast_cost_choice(player, object, cast, step) {
            SettledChoice::Fixed(cast) => (!self.cast_needs_x_after_costs(object, &cast)
                && self.splice_options(player, object, &cast).next().is_none())
            .then_some(cast),
            SettledChoice::Ask { .. } => None,
        }
    }

    #[cfg(any(feature = "python", test))]
    pub(crate) fn cast_price_after_choices(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        step: CastChoiceStep,
    ) -> Option<ManaCost> {
        let cast = match self.settle_cast_cost_choice(player, object, cast, step) {
            SettledChoice::Fixed(cast) => cast,
            SettledChoice::Ask { cast, .. } => {
                // Quote the current route if it can still finish as
                // priced. The next prompt prices its remaining choices.
                self.payable_cast_branch(player, object, &cast)?;
                cast
            }
        };
        let mut price = self.effective_spell_cost(player, object, &cast, None)?;
        if self.cast_needs_x_after_costs(object, &cast) {
            price.x = self.casting_mana_cost(object, &cast)?.x;
            for cost in cast
                .announced_costs
                .printed_payments(cast.spell(&self.state[object]))
            {
                if let Some(mana) = cost.mana() {
                    price.x = price.x.saturating_add(mana.x);
                }
            }
        }
        Some(price)
    }

    fn settle_cast_cost_choice(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        step: CastChoiceStep,
    ) -> SettledChoice {
        match step {
            CastChoiceStep::Alternative(start) => {
                match self.settle_alternative_costs(player, object, cast, start) {
                    SettledChoice::Fixed(cast) => self.settle_additional(player, object, cast, 0),
                    ask => ask,
                }
            }
            CastChoiceStep::Additional(start) => {
                self.settle_additional(player, object, cast, start)
            }
            CastChoiceStep::Casualty(start) => self.settle_casualty(player, object, cast, start),
            CastChoiceStep::Conspire(index) => self.settle_conspire(player, object, cast, index),
        }
    }

    fn settle_additional(
        &self,
        player: PlayerId,
        object: ObjectId,
        mut cast: CastChoices,
        start: usize,
    ) -> SettledChoice {
        let choices = self.choice_additional_costs(object, &cast);
        for (index, &option) in choices.iter().enumerate().skip(start) {
            if !cast.additional_open(option) {
                continue;
            }
            let paid = cast.with_additional(option);
            if self
                .cast_tail_cost_from(player, object, &paid, index + 1)
                .is_none()
            {
                continue;
            }
            if self
                .cast_tail_cost_from(player, object, &cast, index + 1)
                .is_some()
            {
                return SettledChoice::Ask {
                    cast,
                    step: CastChoiceStep::Additional(index),
                };
            }
            cast = paid;
        }
        self.settle_casualty(player, object, cast, 0)
    }

    /// Ask about the first casualty instance from `start` on that can be paid
    /// beside the costs already chosen. Declining is then always legal.
    fn settle_casualty(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        start: usize,
    ) -> SettledChoice {
        for (index, instance) in self
            .casualty_instances(player, object, &cast)
            .into_iter()
            .enumerate()
            .skip(start)
        {
            let paid = cast.with_grant(AnnouncedCost::Casualty(instance.grant));
            if self.payable_cast_branch(player, object, &paid).is_some() {
                return SettledChoice::Ask {
                    cast,
                    step: CastChoiceStep::Casualty(index),
                };
            }
        }
        self.settle_conspire(player, object, cast, 0)
    }

    /// The instances of casualty `object` has as `player` casts it, one per
    /// granting static.
    pub(crate) fn casualty_instances(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> smallvec::SmallVec<[CasualtyInstance; 2]> {
        let mut instances = smallvec::SmallVec::new();
        if !self.with_layer_board(|board| board.has_feature(BoardFeature::SpellsHaveCasualty)) {
            return instances;
        }
        self.for_each_functioning_static(Some(player), |source, ability| {
            if let StaticAbility::SpellsHaveCasualty { predicate, power } = ability {
                if cast.matches_spell(self, object, predicate, Asker::Source(source.object)) {
                    instances.push(CasualtyInstance {
                        grant: CostGrant {
                            source: source.object,
                            key: self.static_grant_key(source),
                        },
                        power: *power,
                    });
                }
            }
        });
        instances
    }

    /// The paid casualty instances of `cast`.
    fn paid_casualty<'a>(
        &self,
        object: ObjectId,
        cast: &'a CastChoices,
    ) -> impl Iterator<Item = CasualtyInstance> + 'a {
        let instances = if cast.announced_costs.casualty_grants().next().is_some() {
            self.casualty_instances(self.caster_of(object, cast), object, cast)
        } else {
            smallvec::SmallVec::new()
        };
        instances.into_iter().filter(move |instance| {
            cast.announced_costs
                .entries()
                .contains(&AnnouncedCost::Casualty(instance.grant))
        })
    }

    /// A complete cost branch must leave a legal choice of modes and targets.
    fn payable_cast_branch(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<ManaCost> {
        self.announced_cast(player, object, cast, |game, object, cast| {
            let spell = cast.spell(&game.state[object]);
            // Splice choices follow announcement, so they must pay the chosen X.
            let spliced = cast.announced_costs.spliced().next().is_some();
            let announced;
            let cast = if !spliced && game.cast_needs_x_after_costs(object, cast) {
                let x = game
                    .legal_x_values(player, object, cast, XAnnouncements::Scan(0..=u8::MAX))
                    .next()?;
                announced = game.announced(object, cast.clone(), x);
                &announced
            } else {
                cast
            };
            if (!spell.spell_effects.is_empty() || spliced)
                && !game.spell_targets_available(
                    player,
                    object,
                    cast,
                    &candidate_clauses(spell, &[], &cast.announced_costs),
                )
            {
                return None;
            }
            if let Some(rule) = spell.spell_modes() {
                // For a choose-one tier, pricing can prove mode legality too.
                let priced_by_mode = !rule.costs.is_empty()
                    && rule.up_to.is_none()
                    && rule.when_kicked.is_none()
                    && cast.priced_modes == 0;
                if !priced_by_mode
                    && matches!(
                        game.spell_mode_selection(player, object, cast, &[]),
                        ModeSelection::Impossible
                    )
                {
                    return None;
                }
            }
            game.probe_spell_cost(player, object, cast, None, None)
        })
    }

    fn payable_cast_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<ManaCost> {
        // CR 601.2b: the announced X must reach a permission's minimum.
        if let Some(floor) = self
            .cast_play_permission(object, cast)
            .and_then(|permission| permission.terms().predicate.min_mana_value())
        {
            let spell = cast.spell(&self.state[object]);
            if cast.mana_value(&self.state[object], spell) < floor {
                return None;
            }
        }
        self.cast_tail_cost_from(player, object, cast, 0)
            .or_else(|| {
                self.payable_alternative_branches(player, object, cast, 0)
                    .next()
                    .map(|(_, _, cost)| cost)
            })
    }

    /// The first payable continuation once alternative costs are settled.
    fn cast_tail_cost_from(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        start: usize,
    ) -> Option<ManaCost> {
        // Decline all first. Only build the list if a later acceptance
        // might unlock a target or mode required for a legal cast.
        self.payable_cast_branch(player, object, cast).or_else(|| {
            self.choice_additional_costs(object, cast)
                .iter()
                .enumerate()
                .skip(start)
                .find_map(|(index, &option)| {
                    if !cast.additional_open(option) {
                        return None;
                    }
                    let paid = cast.with_additional(option);
                    self.cast_tail_cost_from(player, object, &paid, index + 1)
                })
        })
    }

    fn choice_additional_costs(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> smallvec::SmallVec<[(usize, &AdditionalCost); 2]> {
        let mut choices: smallvec::SmallVec<[_; 2]> = cast
            .spell(&self.state[object])
            .additional_costs
            .iter()
            .enumerate()
            .filter(|(_, cost)| cost.is_cast_choice())
            .collect();
        choices.sort_unstable_by_key(|(slot, cost)| (cost.tail_choice_rank(), *slot));
        choices
    }

    /// Whether the alternative `cost` may be offered now (CR 118.9a): none
    /// is chosen yet, X is not announced, and its condition holds. Sneak is
    /// available only during the caster's own declare blockers step.
    fn alternative_open(
        &self,
        player: PlayerId,
        cost: &AlternativeCost,
        cast: &CastChoices,
        spell: &PrintedCharacteristics,
    ) -> bool {
        permits_alternative_cost(cast, spell)
            && cost.text_swap().is_none()
            && cost
                .condition()
                .is_none_or(|condition| self.check_static_condition(condition, player))
            && match cost.keyword() {
                Some(PlayKeyword::Sneak) => self.can_sneak(player),
                // CR 702.117a. The two-seat game has no teammates. Cast history
                // is recorded on completion, so the announced spell cannot count itself.
                Some(PlayKeyword::Surge) => {
                    self.state.turn.count(
                        player,
                        crate::state::ability::HistoryTurn::ThisTurn,
                        crate::state::ability::TurnCount::SpellsCast,
                    ) > 0
                }
                _ => true,
            }
    }

    /// Who casts `object` under `cast`: the holder of the play grant it is
    /// cast through (possibly an opponent), else its owner casting from hand.
    pub(crate) fn caster_of(&self, object: ObjectId, cast: &CastChoices) -> PlayerId {
        if cast.origin.is_some() {
            if let Some(spell) = self.spell_on_stack(object) {
                return spell.controller;
            }
        }
        if let Some(PlayRoute::Grant(key)) = cast.route {
            if let Some(caster) = self
                .grant_by_key(object, key)
                .and_then(|grant| self.grant_player(grant))
            {
                return caster;
            }
        }
        self.state[object].owner
    }

    /// The cost the pending cost choice asks about at `step`.
    pub(crate) fn cast_cost_prompt(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        step: CastChoiceStep,
    ) -> Option<CastCostPrompt<'_>> {
        Some(match step {
            CastChoiceStep::Alternative(index) => {
                let cost = self
                    .alternative_costs(object, cast)
                    .into_iter()
                    .nth(index)?;
                CastCostPrompt::Alternative(index, cost)
            }
            CastChoiceStep::Additional(index) => {
                let &(slot, cost) = self
                    .choice_additional_costs(object, cast)
                    .get(index)
                    .filter(|&&option| cast.additional_open(option))?;
                CastCostPrompt::Additional(index, slot, cost)
            }
            CastChoiceStep::Casualty(index) => {
                let instance = *self.casualty_instances(player, object, cast).get(index)?;
                CastCostPrompt::Casualty(index, instance)
            }
            CastChoiceStep::Conspire(index) => {
                let grant = *self.conspire_grants(player, object, cast).get(index)?;
                CastCostPrompt::Conspire(index, grant)
            }
        })
    }

    /// The free-cast grants on `player` that cover this spell.
    fn matching_free_cast_grants<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        cast: &'a CastChoices,
    ) -> impl Iterator<Item = Timestamp> + 'a {
        self.state
            .effects
            .has_player_effect(player, PlayerEffectRecord::NextSpellFree)
            .then(|| self.player_effects(player))
            .into_iter()
            .flatten()
            .filter_map(move |effect| match &effect.modification {
                Modification::NextSpellFree(predicate)
                    if cast.matches_spell(self, object, predicate, Asker::Rules) =>
                {
                    Some(effect.timestamp)
                }
                _ => None,
            })
    }

    /// A free-cast grant supplies an alternative cost. Optional additional
    /// costs remain available after selecting it (CR 118.9a, d).
    pub(super) fn free_cast_offered(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> bool {
        if cast.resolving
            || self
                .matching_free_cast_grants(player, object, cast)
                .next()
                .is_none()
        {
            return false;
        }
        permits_alternative_cost(cast, cast.spell(&self.state[object]))
    }

    pub(super) fn settle_free_cast_choice(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
    ) -> Option<CastChoices> {
        if !self.free_cast_offered(player, object, &cast) {
            return Some(cast);
        }
        let board = self.layer_board();
        let prohibitions = &board.play_rules[player.0].cast_prohibitions;
        let free = cast.clone().without_mana_cost()?;
        if self
            .cast_branch_cost(player, object, &free, prohibitions)
            .is_none()
        {
            return Some(cast);
        }
        self.cast_branch_cost(player, object, &cast, prohibitions)
            .is_none()
            .then_some(free)
    }

    /// Whether a free-cast or paid-cast answer has a legal continuation.
    /// Declining the free cast still allows other alternative costs.
    pub(super) fn cast_branch_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        prohibitions: &[CastProhibition],
    ) -> Option<ManaCost> {
        let price = |cast: &CastChoices| {
            if !prohibitions.is_empty() && cast.prohibited_by(self, object, prohibitions) {
                return None;
            }
            self.payable_cast_cost(player, object, cast)
        };
        price(cast).or_else(|| {
            // Rule out fixed costs before scanning the board for restricted mana.
            // A prohibition can itself make a higher X the first legal choice.
            if !self.cast_needs_x_before_costs(object, cast)
                || (prohibitions.is_empty() && !self.nonzero_x_can_help(player, object, cast))
            {
                return None;
            }
            self.legal_x_values(player, object, cast, XAnnouncements::Scan(1..=u8::MAX))
                .find_map(|x| price(&self.announced(object, cast.clone(), x)))
        })
    }

    /// The mana value a spell must reach before all of `player`'s mana can
    /// pay for it (CR 106.6), 0 when none is restricted this way. Pooled mana
    /// counts, and so does mana an untapped permanent's mana ability could
    /// still add mid-cast (CR 605.3b).
    pub(super) fn restricted_spend_mana_value(&self, player: PlayerId) -> u8 {
        let pooled = self.state.players[player.0]
            .mana_pool
            .mana()
            .max_spell_min_mana_value();
        let board = self.layer_board();
        let mut board_max = 0;
        for permanent in self.iter_battlefield_permanents(player) {
            let Some(tapped) = self.state.permanents[permanent].as_ref().map(|p| p.tapped) else {
                continue;
            };
            let Some(raw) = board.get(permanent) else {
                continue;
            };
            if !tapped {
                for ability in &raw.mana_abilities {
                    board_max = board_max.max(ability.mana.max_spell_min_mana_value());
                }
            }
            for ability in &raw.activated_abilities {
                if tapped && ability.taps_source() {
                    continue;
                }
                if let Some((output, _)) = ability.mana_parts() {
                    board_max = board_max.max(mana_output_min_spell_mana_value(output));
                }
            }
            for ability in &raw.triggered_mana_abilities {
                if let TriggeredManaOutput::Fixed(mana)
                | TriggeredManaOutput::FixedIfProduced { mana, .. } = &ability.output
                {
                    board_max = board_max.max(mana.max_spell_min_mana_value());
                }
            }
        }
        pooled.max(board_max)
    }

    /// An otherwise uncastable spell may gain a legal target (CR 601.2c)
    /// or access to restricted mana as X increases.
    fn nonzero_x_can_help(&self, player: PlayerId, object: ObjectId, cast: &CastChoices) -> bool {
        self.restricted_spend_mana_value(player) > 0
            || self
                .cast_play_permission(object, cast)
                .is_some_and(|permission| permission.terms().predicate.min_mana_value().is_some())
            || (cast
                .spell(&self.state[object])
                .mana_cost
                .as_ref()
                .is_some_and(|cost| cost.x > 0)
                && self.x_target_clauses(object, cast).is_some())
    }

    /// Offer the alternative costs from `start` on. `Fixed` continues to the
    /// additional costs, with an alternative taken when declining leaves no
    /// payable cast.
    fn settle_alternative_costs(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        start: usize,
    ) -> SettledChoice {
        let mut payable = self.payable_alternative_branches(player, object, &cast, start);
        let Some((first, index, _)) = payable.next() else {
            drop(payable);
            return SettledChoice::Fixed(cast);
        };
        // Declining can lead to another alternative or the normal cost.
        if self.cast_tail_cost_from(player, object, &cast, 0).is_some() || payable.next().is_some()
        {
            drop(payable);
            SettledChoice::Ask {
                cast,
                step: CastChoiceStep::Alternative(index),
            }
        } else {
            SettledChoice::Fixed(first)
        }
    }

    /// The alternatives from `start` on that are open and leave a payable
    /// cast, with the cast that takes each and its index.
    fn payable_alternative_branches<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        cast: &'a CastChoices,
        start: usize,
    ) -> impl Iterator<Item = (CastChoices, usize, ManaCost)> + 'a {
        let costs = if cast.alternative.is_none() {
            self.alternative_costs(object, cast)
        } else {
            Vec::new()
        };
        (start..costs.len()).filter_map(move |index| {
            let spell = cast.spell(&self.state[object]);
            if !self.alternative_open(player, &costs[index], cast, spell) {
                return None;
            }
            // A permission with its own cost (flashback, "without paying")
            // is already an alternative cost (CR 118.9a).
            if self
                .cast_play_permission(object, cast)
                .is_some_and(|permission| permission.terms().cost != PlayCost::Normal)
            {
                return None;
            }
            let accepted = cast
                .clone()
                .choose_alternative(CastAlternative::Cost(index))?
                .replacing_x(true, &costs[index]);
            // CR 107.3c: X is the exiled card's mana value, so the cost is
            // payable when some card in hand makes it so.
            if costs[index].exile_from_hand_mana_value_x().is_some() {
                // Cast prohibitions on the announced mana value apply here too.
                let cost = self
                    .legal_x_values(player, object, &accepted, XAnnouncements::Menu)
                    .find_map(|x| {
                        let probe = CastChoices {
                            x,
                            ..accepted.clone()
                        };
                        self.cast_tail_cost_from(player, object, &probe, 0)
                    });
                return cost.map(|cost| (accepted, index, cost));
            }
            self.cast_tail_cost_from(player, object, &accepted, 0)
                .map(|cost| (accepted, index, cost))
        })
    }

    /// The alternative costs a cast may take: the printed ones in printed
    /// order, then each functioning grant to the caster in announcement order
    /// (CR 118.9a, 601.2b), deduplicated by value. Cleave is bound to its face and
    /// never offered here.
    pub(crate) fn alternative_costs(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<AlternativeCost> {
        self.with_layer_board(|board| {
            self.distinct_alternatives(board, object, cast)
                .cloned()
                .collect()
        })
    }

    fn distinct_alternatives<'a>(
        &'a self,
        board: &'a super::statics::LayerBoard,
        object: ObjectId,
        cast: &'a CastChoices,
    ) -> impl Iterator<Item = &'a AlternativeCost> {
        let printed = &cast.spell(&self.state[object]).alternative_costs;
        let mut seen = smallvec::SmallVec::<[&AlternativeCost; 4]>::new();
        printed
            .iter()
            .chain(
                self.available_alternative_grants(board, object, cast)
                    .map(|(cost, _)| cost),
            )
            .filter(move |cost| {
                if cost.text_swap().is_some() || seen.contains(cost) {
                    return false;
                }
                seen.push(*cost);
                true
            })
    }

    fn available_alternative_grants<'a>(
        &'a self,
        board: &'a super::statics::LayerBoard,
        object: ObjectId,
        cast: &'a CastChoices,
    ) -> impl Iterator<Item = (&'a AlternativeCost, Option<AbilityKey>)> {
        let grants = if board.has_feature(BoardFeature::SpellsHaveAlternative) {
            &board.play_rules[self.caster_of(object, cast).0].alternatives[..]
        } else {
            &[]
        };
        grants.iter().filter_map(move |grant| {
            if !grant.origin.matches(self.casting_zone(object)) {
                return None;
            }
            let spend = if grant.unlimited {
                None
            } else {
                Some(
                    grant
                        .once_keys
                        .iter()
                        .copied()
                        .find(|key| !self.once_each_turn_spent(*key))?,
                )
            };
            grant
                .predicate
                .as_deref()
                .is_none_or(|predicate| {
                    cast.matches_spell(self, object, predicate, Asker::Source(grant.source))
                })
                .then_some((&grant.cost, spend))
        })
    }

    /// The once-each-turn grant the cast's chosen alternative cost spends
    /// (CR 118.9): none when a printed alternative or an unlimited grant
    /// offers the same cost, else the first source not yet spent.
    fn once_each_turn_alternative_key(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<AbilityKey> {
        let chosen = self.chosen_alternative(object, cast)?;
        if cast
            .spell(&self.state[object])
            .alternative_costs
            .contains(&chosen)
        {
            return None;
        }
        self.with_layer_board(|board| {
            let mut spend = None;
            for (cost, key) in self.available_alternative_grants(board, object, cast) {
                if *cost == chosen {
                    let key = key?;
                    spend.get_or_insert(key);
                }
            }
            spend
        })
    }

    /// The alternative cost `cast` took from the list, if it took one.
    pub(crate) fn chosen_alternative(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<AlternativeCost> {
        match cast.alternative? {
            CastAlternative::TextSwap(keyword) => cast
                .spell(&self.state[object])
                .text_swap_alternative(keyword)
                .cloned(),
            CastAlternative::Cost(index) => self.with_layer_board(|board| {
                self.distinct_alternatives(board, object, cast)
                    .nth(index)
                    .cloned()
            }),
            _ => None,
        }
    }

    /// The keyword a cast is recorded with (`cast_with`): its alternative
    /// cost's keyword, Warp, or the play permission's keyword.
    pub(crate) fn cast_keyword(&self, object: ObjectId, cast: &CastChoices) -> Option<PlayKeyword> {
        self.cast_keyword_or(object, cast, || {
            self.cast_play_permission(object, cast)
                .as_ref()
                .and_then(PlayPermission::keyword)
        })
    }

    // CR 702.190a — Sneak supplies instant timing only when it is the
    // chosen keyword. Reuse the resolved route even for alternative costs.
    pub(super) fn granted_flash(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        permission: Option<&PlayPermission<'_>>,
    ) -> bool {
        permission.is_some_and(|p| p.terms().flash)
            || self.cast_keyword_or(object, cast, || {
                permission.and_then(PlayPermission::keyword)
            }) == Some(PlayKeyword::Sneak)
    }

    fn cast_keyword_or(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        permission_keyword: impl FnOnce() -> Option<PlayKeyword>,
    ) -> Option<PlayKeyword> {
        if cast.window_keyword.is_some() {
            return cast.window_keyword;
        }
        match cast.alternative {
            Some(CastAlternative::Cost(_) | CastAlternative::TextSwap(_)) => self
                .chosen_alternative(object, cast)
                .and_then(|cost| cost.keyword()),
            Some(CastAlternative::Warp) => Some(PlayKeyword::Warp),
            _ => permission_keyword(),
        }
    }

    /// The non-mana cost the cast pays with its mana: its chosen alternative
    /// cost's, or the play permission's (sneak granted to a card).
    pub(crate) fn cast_nonmana(
        &self,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<crate::state::ability::PaymentCost> {
        if let Some(CastAlternative::PayCountersManaValue(kind)) = cast.alternative {
            let card = &self.state[object];
            return PlayCost::PayCountersManaValue(kind)
                .mana_value_payment(cast.mana_value(card, cast.spell(card)));
        }
        if cast.alternative == Some(CastAlternative::Discard) {
            return PlayCost::Discard.nonmana();
        }
        match self.chosen_alternative(object, cast) {
            Some(cost) => cost
                .nonmana()
                .map(|cost| cost.with_announced_hand_exile(cast.x)),
            None => self
                .cast_play_permission(object, cast)
                .and_then(|permission| permission.terms().cost.nonmana()),
        }
    }

    /// Whether the cast takes sneak, printed or granted (CR 702.190a).
    pub(crate) fn cast_sneaks(&self, object: ObjectId, cast: &CastChoices) -> bool {
        self.cast_keyword(object, cast) == Some(PlayKeyword::Sneak)
    }

    fn alternative_cost_available(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> bool {
        self.payable_alternative_branches(player, object, cast, 0)
            .next()
            .is_some()
    }

    pub(crate) fn cast_cost_choice_action(
        &mut self,
        player: PlayerId,
        pay: bool,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::CastCostChoice {
            player: chooser,
            object,
            cast,
            step,
        }) = &self.pending_choice
        else {
            return Err(AgentError("no cast cost choice is pending".into()));
        };
        if *chooser != player {
            return Err(AgentError("wrong player for cast cost choice".into()));
        }
        let object = *object;
        let x_after_alternative = matches!(*step, CastChoiceStep::Alternative(_))
            && self.alternatives_before_x(object, cast);
        let (answered, next) = self
            .cast_cost_prompt(player, object, cast, *step)
            .ok_or_else(|| AgentError("missing cast cost".into()))?
            .answer(cast, pay)?;
        self.pending_choice = None;
        if x_after_alternative
            && matches!(next, CastChoiceStep::Additional(_))
            && self.cast_needs_x_before_costs(object, &answered)
        {
            self.pending_choice = Some(PendingChoice::AnnounceX {
                player,
                object,
                cast: answered,
            });
            return Ok(());
        }
        self.begin_cast_cost_choice(player, object, answered, next)
    }

    /// The generic part of `card`'s total cost that `cast` lets `player`
    /// pay by waterbending: a required waterbend additional cost, an
    /// optional one once chosen, or all of a cost granted as
    /// "waterbending {X}" (Hama).
    pub(crate) fn cast_waterbend_generic(&self, object: ObjectId, cast: &CastChoices) -> u8 {
        let card_ref = cast.spell(&self.state[object]);
        let waterbend = card_ref
            .payment_costs()
            .chain(cast.announced_costs.printed_payments(card_ref))
            .fold(0u8, |sum, cost| {
                sum.saturating_add(cost.waterbend_generic(cast.x))
            });
        let granted = self
            .cast_play_permission(object, cast)
            .is_some_and(|permission| permission.terms().cost == PlayCost::WaterbendManaValue);
        if granted {
            u8::MAX
        } else {
            waterbend
        }
    }

    /// Announce waterbend against the priced spell (CR 601.2f).
    pub(super) fn spell_help_source<'a>(
        &self,
        object: ObjectId,
        cast: &'a CastChoices,
        cost: &ManaCost,
    ) -> HelpSource<'a> {
        let waterbend = self
            .cast_waterbend_generic(object, cast)
            .min(cost.generic());
        HelpSource::spell(object, cast, waterbend)
    }

    /// How `player` may pay part of the spell `object` without mana on the
    /// current board (CR 601.2h): its printed and granted convoke, improvise
    /// and delve, combined with the `waterbend` announced at CR 601.2f.
    pub(super) fn spell_help(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        waterbend: u8,
        generic: bool,
    ) -> Help {
        let mut help = Help {
            waterbend,
            ..Default::default()
        };
        let mut grant = |assist| match assist {
            ManaPaymentAssist::Convoke => help.convoke = true,
            ManaPaymentAssist::Improvise => help.improvise = generic,
            ManaPaymentAssist::Delve => help.delve = generic.then_some(object),
        };
        cast.spell(&self.state[object])
            .mana_assists
            .iter()
            .for_each(&mut grant);
        if self.with_layer_board(|board| board.has_feature(BoardFeature::SpellsHaveAssist)) {
            self.for_each_functioning_static(Some(player), |source, ability| {
                if let StaticAbility::SpellsHaveAssist {
                    predicate,
                    origin,
                    assist,
                } = ability
                {
                    if self.spell_subject_matches(
                        object,
                        cast,
                        predicate,
                        *origin,
                        Asker::Source(source.object),
                    ) {
                        grant(*assist);
                    }
                }
            });
        }
        help
    }

    pub(super) fn spell_mode_selection(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        chosen: &[usize],
    ) -> ModeSelection {
        let spell = cast.spell(&self.state[object]);
        let Some(rule) = spell.spell_modes() else {
            return ModeSelection::Complete;
        };
        let mode_legal = |mode| self.spell_mode_legal(player, object, cast, rule, mode);
        match spell.fixed_spell_modes(&cast.announced_costs) {
            Some(fixed) => {
                let payable = rule.escalate.is_none()
                    || self.can_pay_cast(
                        player,
                        object,
                        &CastChoices {
                            priced_modes: fixed.iter().fold(0, |mask, &mode| mask | mode_bit(mode)),
                            ..cast.clone()
                        },
                    );
                if payable
                    && (chosen.is_empty() || chosen == fixed)
                    && fixed.into_iter().all(|mode| {
                        if rule.escalate.is_some() {
                            self.mode_has_targets(player, object, cast, mode)
                        } else {
                            mode_legal(mode)
                        }
                    })
                {
                    ModeSelection::Complete
                } else {
                    ModeSelection::Impossible
                }
            }
            _ => self.mode_selection(
                player,
                rule,
                chosen,
                i32::from(cast.x),
                0,
                0,
                cast.announced_costs.has_optional_additional_cost(),
                mode_legal,
            ),
        }
    }

    fn spell_mode_legal(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        rule: &Modes,
        mode: usize,
    ) -> bool {
        if !rule.has_mode_costs() {
            self.mode_has_targets(player, object, cast, mode)
        } else {
            self.payable_mode_cost(player, object, cast, mode, None)
                .is_some()
        }
    }

    fn mode_has_targets(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        mode: usize,
    ) -> bool {
        let requirements = candidate_clauses(
            cast.spell(&self.state[object]),
            &[mode],
            &cast.announced_costs,
        );
        self.spell_targets_available(player, object, cast, &requirements)
    }

    fn begin_mode_selection(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        mut cast: CastChoices,
    ) -> Result<(), AgentError> {
        if !cast.count_announced {
            if let Some((slot, _)) = cast.spell(&self.state[object]).counted_additional_cost() {
                match self
                    .additional_count_options(player, object, &cast, slot)
                    .as_slice()
                {
                    [] => return Err(AgentError("no payable additional count".into())),
                    &[only] => cast = self.with_additional_count(object, &cast, slot, only),
                    _ => {
                        self.pending_choice = Some(PendingChoice::AnnounceAdditionalCount {
                            player,
                            object,
                            cast,
                            slot,
                        });
                        return Ok(());
                    }
                }
            }
        }
        if cast.emerge.is_none() && self.cast_emerge_from(object, &cast).is_some() {
            match self.emerge_options(player, object, &cast).as_slice() {
                [] => return Err(AgentError("no payable emerge cost".into())),
                &[permanent] => cast.emerge = Some(permanent),
                _ => {
                    self.pending_choice = Some(PendingChoice::EmergeSacrifice {
                        player,
                        object,
                        cast,
                    });
                    return Ok(());
                }
            }
        }
        if cast.harmonize.is_unchosen() && self.cast_harmonizes(object, &cast) {
            match self.harmonize_options(player, object, &cast).as_slice() {
                [] => return Err(AgentError("no payable harmonize cost".into())),
                &[harmonize] => cast.harmonize = harmonize,
                _ => {
                    self.pending_choice = Some(PendingChoice::HarmonizeTap {
                        player,
                        object,
                        cast,
                    });
                    return Ok(());
                }
            }
        }
        if cast.additional_cost.is_none() && self.spell_cost_branches(object, &cast).len() > 1 {
            match self.spell_cost_options(player, object, &cast).as_slice() {
                [] => return Err(AgentError("no payable additional cost".into())),
                [index] => {
                    return self.begin_mode_selection(
                        player,
                        object,
                        CastChoices {
                            additional_cost: Some(*index),
                            ..cast
                        },
                    );
                }
                _ => {
                    self.pending_choice = Some(PendingChoice::AdditionalCost {
                        player,
                        object,
                        cast,
                    });
                    return Ok(());
                }
            }
        }
        while self.hybrid_options(player, object, &cast).is_some() {
            match self.payable_hybrid_options(player, object, &cast) {
                [false, false] => return Err(AgentError("no payable hybrid cost".into())),
                [true, true] => {
                    self.pending_choice = Some(PendingChoice::AnnounceHybrid {
                        player,
                        object,
                        cast,
                    });
                    return Ok(());
                }
                [_, second] => {
                    cast = self
                        .cast_with_hybrid_side(player, object, cast, usize::from(second))
                        .unwrap();
                }
            }
        }
        self.advance_spell_modes(player, object, cast, Vec::new())
    }

    /// Whether this cast uses a harmonize permission, printed or granted.
    fn cast_harmonizes(&self, object: ObjectId, cast: &CastChoices) -> bool {
        cast.route.is_some() && self.cast_keyword(object, cast) == Some(PlayKeyword::Harmonize)
    }

    /// The permanents the cast may sacrifice to emerge (CR 702.119a).
    fn cast_emerge_from(&self, object: ObjectId, cast: &CastChoices) -> Option<Box<CardPredicate>> {
        match self.chosen_alternative(object, cast)? {
            AlternativeCost::Emerge { from, .. } => Some(from),
            _ => None,
        }
    }

    /// Each creature `player` may tap to harmonize `object`. Tapping is not a
    /// {T} cost, so summoning sickness doesn't matter (CR 302.6). Two of equal
    /// power are alike when their taps give up the same mana.
    fn harmonize_creatures(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<HarmonizeCreature> {
        let creatures: Vec<_> = self
            .iter_battlefield_permanents(player)
            .filter(|&id| !self.live_permanent(id).tapped)
            .filter_map(|id| {
                let view = self.characteristics(id);
                view.is_creature()
                    .then(|| (id, i64::from(harmonize_power(&view))))
            })
            .collect();
        let uses = self.spell_tap_uses(player, object, cast, &creatures);
        creatures
            .iter()
            .zip(uses)
            .map(|(&(id, reduction), tap)| HarmonizeCreature {
                object: self.live_permanent(id).object,
                reduction,
                like: tap.like,
                free: tap.free,
            })
            .collect()
    }

    /// Declining, then each creature whose tap leaves the cast payable
    /// (CR 601.2h).
    pub(crate) fn harmonize_options(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<HarmonizeTap> {
        let payable = |harmonize| {
            self.can_pay_cast(
                player,
                object,
                &CastChoices {
                    harmonize,
                    ..cast.clone()
                },
            )
        };
        let mut options = Vec::new();
        if payable(HarmonizeTap::Declined) {
            options.push(HarmonizeTap::Declined);
        }
        let creatures = self.harmonize_creatures(player, object, cast);
        let mut answers: Vec<bool> = Vec::with_capacity(creatures.len());
        for creature in creatures {
            let tap = HarmonizeTap::Creature(creature.object);
            let answer = creature
                .like
                .map_or_else(|| payable(tap), |like| answers[like]);
            debug_assert_eq!(answer, payable(tap), "like creatures pay differently");
            if answer {
                options.push(tap);
            }
            answers.push(answer);
        }
        options
    }

    /// The generic mana the announced `creature` takes off the cost: its
    /// power when tapped to harmonize (CR 702.180a).
    pub(crate) fn harmonize_reduction(&self, creature: ObjectId) -> u8 {
        self.state
            .permanent_of(creature)
            .map_or(0, |id| harmonize_power(&self.characteristics(id)))
    }

    /// Each permanent `player` may sacrifice to emerge `object`: any that
    /// matches the quality (CR 702.119a).
    fn emerge_candidates<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        from: &'a CardPredicate,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.cost_candidates(player, How::Sacrificed, from, Asker::Source(object))
            .map(|id| self.live_permanent(id).object)
    }

    /// Each permanent whose sacrifice leaves the cast payable (CR 601.2h).
    pub(crate) fn emerge_options(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<ObjectId> {
        let Some(from) = self.cast_emerge_from(object, cast) else {
            return Vec::new();
        };
        self.emerge_candidates(player, object, &from)
            .filter(|&permanent| {
                self.can_pay_cast(
                    player,
                    object,
                    &CastChoices {
                        emerge: Some(permanent),
                        ..cast.clone()
                    },
                )
            })
            .collect()
    }

    /// Answer the pending emerge choice: the `permanent` to sacrifice.
    pub(crate) fn emerge_sacrifice_action(
        &mut self,
        player: PlayerId,
        permanent: ObjectId,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::EmergeSacrifice {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no emerge choice is pending".into()));
        };
        let answered = CastChoices {
            emerge: Some(permanent),
            ..cast.clone()
        };
        if chooser != player
            || !self.cast_emerge_from(object, cast).is_some_and(|from| {
                self.emerge_candidates(player, object, &from)
                    .any(|id| id == permanent)
            })
            || !self.can_pay_cast(player, object, &answered)
        {
            return Err(AgentError("illegal emerge sacrifice".into()));
        }
        self.pending_choice = None;
        self.begin_mode_selection(player, object, answered)
    }

    /// Answer the pending harmonize choice: `creature` to tap, or none.
    pub(crate) fn harmonize_tap_action(
        &mut self,
        player: PlayerId,
        creature: Option<ObjectId>,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::HarmonizeTap {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no harmonize choice is pending".into()));
        };
        let harmonize = creature.map_or(HarmonizeTap::Declined, HarmonizeTap::Creature);
        let tappable = creature.is_none_or(|creature| {
            self.state.permanent_of(creature).is_some_and(|id| {
                self.live_permanent(id).controller == player
                    && !self.is_phased_out(id)
                    && !self.live_permanent(id).tapped
                    && self.characteristics(id).is_creature()
            })
        });
        let answered = CastChoices {
            harmonize,
            ..cast.clone()
        };
        if chooser != player || !tappable || !self.can_pay_cast(player, object, &answered) {
            return Err(AgentError("illegal harmonize tap".into()));
        }
        self.pending_choice = None;
        self.begin_mode_selection(player, object, answered)
    }

    fn advance_spell_modes(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        chosen_modes: Vec<usize>,
    ) -> Result<(), AgentError> {
        let spell = cast.spell(&self.state[object]);
        let rule = spell.spell_modes();
        let chosen_modes = if chosen_modes.is_empty() {
            spell
                .fixed_spell_modes(&cast.announced_costs)
                .unwrap_or(chosen_modes)
        } else {
            chosen_modes
        };
        let cast = if rule.is_some_and(|rule| rule.escalate.is_some()) {
            CastChoices {
                priced_modes: chosen_modes
                    .iter()
                    .fold(0, |mask, &mode| mask | mode_bit(mode)),
                ..cast
            }
        } else {
            cast
        };
        let needs_choice =
            if let Some(rule) = rule.filter(|r| single_mode_pending(r, &chosen_modes)) {
                (0..rule.modes.len())
                    .any(|mode| self.spell_mode_legal(player, object, &cast, rule, mode))
            } else {
                match self.spell_mode_selection(player, object, &cast, &chosen_modes) {
                    ModeSelection::Complete => {
                        let when_kicked = rule.and_then(|rule| rule.when_kicked);
                        self.finish_mode_choice(player, when_kicked, chosen_modes.len());
                        return self.advance_target_selection(self.spell_targeting(
                            player,
                            object,
                            cast,
                            &chosen_modes,
                        )?);
                    }
                    ModeSelection::Choose(_) => true,
                    ModeSelection::Impossible => false,
                }
            };
        if !needs_choice {
            return Err(AgentError("no legal spell modes".into()));
        }
        self.pending_choice = Some(PendingChoice::SpellMode {
            player,
            object,
            cast,
            chosen_modes,
        });
        Ok(())
    }

    pub(crate) fn hybrid_options(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<[(Color, u8); 2]> {
        let cost = self.unpriced_spell_cost(player, object, cast)?;
        let announce_pairs = self.price_depends_on_hybrid_colors(player, object, cast, &cost);
        cost.hybrid_options(cast.hybrid.unwrap_or_default().count(), announce_pairs)
    }

    pub(crate) fn spell_cost_after_hybrid_choices(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Option<(ManaCost, bool)> {
        let cost = self.unpriced_spell_cost(player, object, cast)?;
        let prefix = cast.hybrid.unwrap_or_default();
        let announce_pairs = self.price_depends_on_hybrid_colors(player, object, cast, &cost);
        let complete = cost
            .hybrid_options(prefix.count(), announce_pairs)
            .is_none();
        let cost = if prefix.count() == 0 {
            cost
        } else {
            cost.with_announced_hybrid(prefix.count(), prefix.mana, announce_pairs)
        };
        Some((cost, complete))
    }

    pub(super) fn cast_with_hybrid_side(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        mode: usize,
    ) -> Option<CastChoices> {
        let side = *self.hybrid_options(player, object, &cast)?.get(mode)?;
        Some(CastChoices {
            hybrid: Some(cast.hybrid.unwrap_or_default().choose(side)),
            ..cast
        })
    }

    pub(super) fn payable_hybrid_options(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> [bool; 2] {
        [0, 1].map(|mode| {
            self.cast_with_hybrid_side(player, object, cast.clone(), mode)
                .is_some_and(|next| self.can_pay_cast(player, object, &next))
        })
    }

    pub(super) fn announce_hybrid_action(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::AnnounceHybrid {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no hybrid announcement is pending".into()));
        };
        let Some(next) = self
            .cast_with_hybrid_side(player, object, cast.clone(), mode)
            .filter(|next| chooser == player && self.can_pay_cast(player, object, next))
        else {
            return Err(AgentError("illegal hybrid announcement".into()));
        };
        self.pending_choice = None;
        self.begin_mode_selection(player, object, next)
    }

    pub(crate) fn activation_hybrid_options(
        ability: &EffectiveActivation,
        hybrid: HybridAnnouncement,
    ) -> Option<[(Color, u8); 2]> {
        ability.mana_cost.hybrid_options(hybrid.count(), false)
    }

    pub(crate) fn activation_cost_after_hybrid_choices(
        ability: &EffectiveActivation,
        hybrid: HybridAnnouncement,
    ) -> ManaCost {
        if hybrid.count() == 0 {
            ability.mana_cost.clone()
        } else {
            ability
                .mana_cost
                .clone()
                .with_announced_hybrid(hybrid.count(), hybrid.mana, false)
        }
    }

    pub(super) fn payable_activation_hybrid_options(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        x: i32,
        hybrid: HybridAnnouncement,
    ) -> [bool; 2] {
        let Some(options) = Self::activation_hybrid_options(ability, hybrid) else {
            return [false, false];
        };
        let x = u8::try_from(x).unwrap_or(u8::MAX);
        [0, 1].map(|mode| {
            let next = hybrid.choose(options[mode]);
            self.activation_hybrid_payable(player, source, ability_index, ability, x, next)
        })
    }

    fn begin_activation_hybrid(
        &mut self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        mut ability: Box<EffectiveActivation>,
        copiable_ability: Option<Arc<CopyException>>,
        x: i32,
        mut hybrid: HybridAnnouncement,
    ) -> Result<(), AgentError> {
        while let Some(options) = Self::activation_hybrid_options(&ability, hybrid) {
            match self.payable_activation_hybrid_options(
                player,
                source,
                ability_index,
                &ability,
                x,
                hybrid,
            ) {
                [false, false] => return Err(AgentError("no payable hybrid cost".into())),
                [true, true] => {
                    self.pending_choice = Some(PendingChoice::ActivationHybrid {
                        player,
                        source,
                        ability_index,
                        ability,
                        copiable_ability,
                        x,
                        hybrid,
                    });
                    return Ok(());
                }
                [_, second] => {
                    hybrid = hybrid.choose(options[usize::from(second)]);
                }
            }
        }
        if hybrid.count() > 0 {
            let announced = Self::activation_cost_after_hybrid_choices(&ability, hybrid);
            ability.mana_cost = match source {
                ActivationSource::Permanent(id) if !ability.has_mode_costs() => {
                    self.price_activation_cost(&self.layer_board(), id, &ability, announced)
                }
                _ => announced,
            };
        }
        self.begin_activation_modes(player, source, ability_index, ability, copiable_ability, x)
    }

    /// CR 602.2b, 601.2d: the Equipment unattached as the cost is chosen
    /// before targets, so its mana value fixes the division.
    pub(super) fn announce_activation_unattach_action(
        &mut self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::ActivationUnattach {
            player: chooser,
            options,
            ..
        }) = &self.pending_choice
        else {
            return Err(AgentError("no unattach announcement is pending".into()));
        };
        if *chooser != player || !options.contains(&object) {
            return Err(AgentError("illegal unattach announcement".into()));
        }
        let Some(PendingChoice::ActivationUnattach {
            source,
            ability_index,
            ability,
            bound,
            copiable_ability,
            x,
            ..
        }) = self.pending_choice.take()
        else {
            unreachable!();
        };
        let mut spent = PaymentReceipt::default();
        spent.contribute(object, How::Unattached, Toward::Printed);
        self.advance_activation_targets(ActivatedTargeting {
            player,
            source,
            ability_index,
            ability,
            bound,
            copiable_ability,
            x,
            targets: Default::default(),
            spent,
        })
    }

    pub(super) fn announce_activation_hybrid_action(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::ActivationHybrid {
            player: chooser,
            source,
            ability_index,
            ability,
            x,
            hybrid,
            ..
        }) = &self.pending_choice
        else {
            return Err(AgentError("no hybrid announcement is pending".into()));
        };
        let Some(side) = Self::activation_hybrid_options(ability, *hybrid)
            .and_then(|options| options.get(mode).copied())
        else {
            return Err(AgentError("illegal hybrid announcement".into()));
        };
        let next = hybrid.choose(side);
        if *chooser != player
            || !self.activation_hybrid_payable(
                player,
                *source,
                *ability_index,
                ability,
                u8::try_from(*x).unwrap_or(u8::MAX),
                next,
            )
        {
            return Err(AgentError("illegal hybrid announcement".into()));
        }
        let Some(PendingChoice::ActivationHybrid {
            source,
            ability_index,
            ability,
            copiable_ability,
            x,
            ..
        }) = self.pending_choice.take()
        else {
            unreachable!();
        };
        self.begin_activation_hybrid(
            player,
            source,
            ability_index,
            ability,
            copiable_ability,
            x,
            next,
        )
    }

    pub(crate) fn spell_cost_options(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<usize> {
        (0..self.spell_cost_branches(object, cast).len())
            .filter(|&index| {
                self.can_pay_cast(
                    player,
                    object,
                    &CastChoices {
                        additional_cost: Some(index),
                        ..cast.clone()
                    },
                )
            })
            .collect()
    }

    pub(crate) fn choose_spell_cost(
        &mut self,
        player: PlayerId,
        index: usize,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::AdditionalCost {
            player: chooser,
            object,
            ref cast,
        }) = self.pending_choice
        else {
            return Err(AgentError("no additional cost choice is pending".into()));
        };
        if chooser != player
            || !self
                .spell_cost_options(player, object, cast)
                .contains(&index)
        {
            return Err(AgentError("illegal additional cost".into()));
        }
        let cast = cast.clone();
        self.pending_choice = None;
        self.begin_mode_selection(
            player,
            object,
            CastChoices {
                additional_cost: Some(index),
                ..cast
            },
        )
    }

    pub(super) fn spell_mode_action(&mut self, action: &Action) -> Result<(), AgentError> {
        let Some(PendingChoice::SpellMode {
            player,
            object,
            cast,
            chosen_modes,
        }) = &self.pending_choice
        else {
            return Err(AgentError("no spell mode is pending".into()));
        };
        let rule = cast.spell(&self.state[object]).spell_modes();
        let legal = if let Some(rule) = rule.filter(|r| single_mode_pending(r, chosen_modes)) {
            matches!(action, Action::ChooseMode { player: chooser, mode }
                if chooser == player && *mode < rule.modes.len()
                    && self.spell_mode_legal(*player, *object, cast, rule, *mode))
        } else {
            matches!(self.spell_mode_selection(*player, *object, cast, chosen_modes),
                ModeSelection::Choose(actions) if actions.contains(action))
        };
        if !legal {
            return Err(AgentError("illegal spell mode".into()));
        }
        let Some(PendingChoice::SpellMode {
            player,
            object,
            cast,
            mut chosen_modes,
        }) = self.pending_choice.take()
        else {
            unreachable!()
        };
        if let Action::ChooseMode { mode, .. } = action {
            chosen_modes.push(*mode);
            let priced = cast
                .spell(&self.state[object])
                .spell_modes()
                .is_some_and(Modes::has_mode_costs);
            let cast = CastChoices {
                priced_modes: cast.priced_modes | if priced { mode_bit(*mode) } else { 0 },
                ..cast
            };
            self.advance_spell_modes(player, object, cast, chosen_modes)
        } else {
            let when_kicked = cast
                .spell(&self.state[object])
                .spell_modes()
                .and_then(|rule| rule.when_kicked);
            self.finish_mode_choice(player, when_kicked, chosen_modes.len());
            self.advance_target_selection(self.spell_targeting(
                player,
                object,
                cast,
                &chosen_modes,
            )?)
        }
    }

    /// With a target-dependent price, a choice that would leave the
    /// spell's total cost unpayable is not offered (CR 601.2f-h).
    pub(super) fn spell_target_filter<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        cast: &'a CastChoices,
        chosen: &'a [Target],
    ) -> Option<impl FnMut(Target) -> bool + 'a> {
        use crate::state::ability::{Aggregate, ObjectProperty, ObjectSelector};

        if cast.additional_cost.is_none() && !self.spell_priced_by_targets(object, cast) {
            return None;
        }

        // Only the contribution to the distinct-target sum varies within
        // this clause. Keep the full payment probe for each new price.
        let spell = cast.spell(&self.state[object]);
        let share = match spell.additional_costs.as_slice() {
            [AdditionalCost::Pay(PaymentCost::CollectEvidenceValue(value))]
                if cast.additional_cost.is_none()
                    && cast.route.is_none()
                    && cast.announced_costs.is_empty()
                    && !self.has_target_price_modifier(object, cast) =>
            {
                match value.as_ref() {
                    EffectValue::Property {
                        of,
                        property: ObjectProperty::ManaValue,
                        aggregate: Aggregate::Sum,
                    } if matches!(of.as_ref(), ObjectSelector::AllTargets) => Some(of.as_ref()),
                    _ => None,
                }
            }
            _ => None,
        };
        let mut payable = std::collections::BTreeMap::new();
        Some(move |target| {
            let probe = || {
                let targets: Vec<_> = chosen.iter().copied().chain([target]).collect();
                self.can_pay_cast_with_targets(player, object, cast, Some(&targets))
            };
            if let (Some(selector), Target::Permanent(id)) = (share, target) {
                let added = if Self::target_contributes(selector, chosen, target) {
                    self.permanent_mana_value(id)
                } else {
                    0
                };
                *payable.entry(added).or_insert_with(probe)
            } else {
                probe()
            }
        })
    }

    fn spell_targeting(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: CastChoices,
        chosen_modes: &[usize],
    ) -> Result<SpellTargeting, AgentError> {
        let spell = self.announced_spell(object)?;
        let bound = if spell.bound.modes().eq(chosen_modes.iter().copied())
            && spell
                .announced_costs
                .spliced()
                .eq(cast.announced_costs.spliced())
        {
            spell.bound.clone()
        } else {
            let card = &self.state[object];
            bind_spell(
                card.definition_id,
                cast.spell(card),
                chosen_modes,
                &cast.announced_costs,
            )
            .ok_or_else(|| AgentError("invalid spell modes or spliced text".into()))?
        };
        Ok(SpellTargeting {
            player,
            object,
            cast,
            bound,
            targets: Default::default(),
        })
    }

    pub(super) fn finish_casting(&mut self, targeting: SpellTargeting) -> Result<(), AgentError> {
        let SpellTargeting { player, object, .. } = targeting;
        let permission = self.cast_play_permission(object, &targeting.cast);
        let keyword = self.cast_keyword_or(object, &targeting.cast, || {
            permission.as_ref().and_then(PlayPermission::keyword)
        });
        let latched_static = match permission {
            Some(PlayPermission::Static(entry)) => Some(entry.ability),
            _ => None,
        };
        let spell = self.announced_spell_mut(object)?;
        let cast = targeting.write_choices_to(spell, keyword == Some(PlayKeyword::Sneak));
        let next_spell_costs = self.next_spell_costs(player, object, &cast);
        self.begin_payment(
            player,
            Operation::Spell {
                object,
                cast,
                next_spell_costs,
                latched_static,
            },
        )
    }

    pub(crate) fn pending_spell_cast_keyword(&self, spell: ObjectId) -> Option<PlayKeyword> {
        let (object, cast) = self.pending_spell_cast()?;
        if object != spell {
            return None;
        }
        if let Some(PendingChoice::Pay { payment, .. }) = &self.pending_choice {
            if let Operation::Spell {
                latched_static: Some(play),
                ..
            } = &payment.operation
            {
                return self.cast_keyword_or(object, cast, || play.keyword);
            }
        }
        self.cast_keyword(object, cast)
    }

    /// The stack object and casting provenance for the active announcement.
    pub(crate) fn pending_spell_cast(&self) -> Option<(ObjectId, &CastChoices)> {
        match self.pending_choice.as_ref()? {
            PendingChoice::AnnounceAdditionalCount { object, cast, .. }
            | PendingChoice::AnnounceX { object, cast, .. }
            | PendingChoice::FreeCastChoice { object, cast, .. }
            | PendingChoice::CastCostChoice { object, cast, .. }
            | PendingChoice::AdditionalCost { object, cast, .. }
            | PendingChoice::HarmonizeTap { object, cast, .. }
            | PendingChoice::EmergeSacrifice { object, cast, .. }
            | PendingChoice::AnnounceHybrid { object, cast, .. }
            | PendingChoice::SpellMode { object, cast, .. } => Some((*object, cast)),
            PendingChoice::ChooseTargets { targeting, .. } => {
                Some((targeting.object, &targeting.cast))
            }
            PendingChoice::DivideAmount { parent, .. } => match parent.as_ref() {
                DivisionParent::Spell(t) => Some((t.object, &t.cast)),
                DivisionParent::Activation(_) | DivisionParent::Trigger { .. } => None,
            },
            PendingChoice::Pay { payment, .. } => match &payment.operation {
                Operation::Spell { object, cast, .. } => Some((*object, cast)),
                Operation::Activation { .. } => None,
            },
            // No public continuation program until simultaneous reveal.
            PendingChoice::Splice { .. }
            | PendingChoice::ActivationMode(_)
            | PendingChoice::ActivatedTarget(_)
            | PendingChoice::ActivationX { .. }
            | PendingChoice::TurnFaceUpX { .. }
            | PendingChoice::ActivationHybrid { .. }
            | PendingChoice::ActivationUnattach { .. } => None,
        }
    }

    /// CR 601.2a–d: publish the partial announcement while choices are open.
    /// Once payment starts, the finalized choices are already on the stack.
    pub(super) fn write_announced_choices(&mut self) -> Result<(), AgentError> {
        let targeting = match &self.pending_choice {
            Some(PendingChoice::ChooseTargets { targeting, .. }) => targeting.clone(),
            Some(PendingChoice::DivideAmount { parent, .. }) => {
                let DivisionParent::Spell(targeting) = parent.as_ref() else {
                    return Ok(());
                };
                targeting.clone()
            }
            Some(PendingChoice::SpellMode {
                player,
                object,
                cast,
                chosen_modes,
                ..
            }) => self.spell_targeting(*player, *object, cast.clone(), chosen_modes)?,
            Some(PendingChoice::AnnounceAdditionalCount {
                player,
                object,
                cast,
                ..
            })
            | Some(PendingChoice::AnnounceX {
                player,
                object,
                cast,
                ..
            })
            | Some(PendingChoice::FreeCastChoice {
                player,
                object,
                cast,
            })
            | Some(PendingChoice::CastCostChoice {
                player,
                object,
                cast,
                ..
            })
            | Some(PendingChoice::AdditionalCost {
                player,
                object,
                cast,
                ..
            })
            | Some(PendingChoice::AnnounceHybrid {
                player,
                object,
                cast,
                ..
            })
            | Some(PendingChoice::HarmonizeTap {
                player,
                object,
                cast,
            }) => self.spell_targeting(*player, *object, cast.clone(), &[])?,
            _ => return Ok(()),
        };
        let sneaked = self.cast_sneaks(targeting.object, &targeting.cast);
        let spell = self.announced_spell_mut(targeting.object)?;
        targeting.write_choices_to(spell, sneaked);
        Ok(())
    }

    fn capture_cast_condition(
        &self,
        object: ObjectId,
        player: PlayerId,
        face: &PrintedCharacteristics,
    ) -> Result<CastConditions, AgentError> {
        let id = self.state[object].definition_id;
        let edited;
        let compiled = match crate::cards::content_pack::default_content_pack().compiled(id, face) {
            Some(compiled) => compiled,
            None => {
                edited = compiler::analyze_face(face, None).map_err(|e| AgentError(e.0))?;
                &edited
            }
        };
        Ok(CastConditions::captured(
            compiled.cast_completed.as_deref().is_some_and(|condition| {
                self.condition_holds(condition, player, None, Some(object), None)
            }),
        ))
    }

    pub(super) fn commit_spell_payment(
        &mut self,
        player: PlayerId,
        payment: Payment,
    ) -> Result<(), AgentError> {
        let Operation::Spell {
            object,
            cast,
            next_spell_costs,
            latched_static,
        } = payment.operation
        else {
            unreachable!("activation prepared before costs")
        };
        let from = self.announced_spell(object)?.cast_from;
        let outside_hand = from != Some(ZoneType::Hand) || self.state[object].owner != player;
        if outside_hand {
            // CR 108.2 / 707.12: a copy cast from exile is not a card played from exile.
            let exiled_card = from == Some(ZoneType::Exile) && self.state[object].is_card();
            self.record_play_outside_hand(player, exiled_card);
        }
        // CR 702.40a: storm granted by a resolved effect is latched onto the
        // spell before it joins the turn's cast spells, so it does not count
        // itself and a later grant can't reach it.
        let granted_storm: Vec<Timestamp> = self
            .player_effects(player)
            .filter_map(|effect| match &effect.modification {
                Modification::NextSpellHasStorm(predicate)
                    if cast.matches_spell(self, object, predicate, Asker::Rules) =>
                {
                    Some(effect.timestamp)
                }
                _ => None,
            })
            .collect();
        let storm = self
            .spell_storm_instances(object, player)
            .saturating_add(granted_storm.len() as u8);
        if storm > 0 {
            self.announced_spell_mut(object)?.storm = storm;
        }
        self.state.record_cast(
            player,
            crate::flow::turn::RecordedCast {
                object,
                profile: cast.profile,
                outside_hand,
                ordinal: 0,
            },
        );
        if cast.spell(&self.state[object]).types.is_creature() {
            self.end_next_creature_cast_flash(player, false);
        }
        // Discounts match when the cost is fixed. Free-cast grants expire on
        // the next matching cast, even when the player paid its mana cost.
        let mut spent = next_spell_costs;
        spent.extend(self.matching_free_cast_grants(player, object, &cast));
        spent.extend(granted_storm);
        if !spent.is_empty() {
            self.end_effects(|effect| {
                effect.affects_player(player) && spent.contains(&effect.timestamp)
            });
        }
        let exiled = cast
            .origin
            .filter(|origin| origin.zone == Some(ZoneType::Exile));
        if let Some(origin) = exiled {
            if let Some(source) = origin.prepared_source {
                self.unprepare(source);
            }
            self.end_until_source_cast_from_exile(origin.object);
        }
        if self.state.effects.awaits_spell(player) {
            let types = cast.spell(&self.state[object]).types;
            self.state.effects.bind_next_spell(player, object, types);
        }
        let permission = latched_static
            .as_deref()
            .map(PlayPermission::Printed)
            .or_else(|| self.cast_play_permission(object, &cast));
        let granted = permission
            .as_ref()
            .map(|p| self.play_entry_modifications(player, p.terms()))
            .unwrap_or_default();
        let keyword = self.cast_keyword_or(object, &cast, || {
            permission.as_ref().and_then(PlayPermission::keyword)
        });
        let enters_with = permission.and_then(|p| p.terms().enters_with);
        for modification in granted {
            self.push_object_effect(object, player, modification);
        }
        let warped = cast.alternative == Some(CastAlternative::Warp);
        if let Some(key) = self.once_each_turn_alternative_key(object, &cast) {
            self.spend_once_each_turn(key);
        }
        if let Some(kind) = enters_with {
            self.push_object_effect(
                object,
                player,
                Modification::replacement(ReplacementEffect::EntersWithCounters {
                    tapped_if: None,
                    on: EntryScope::This,
                    kind,
                    count: managym_state::ability::EffectValue::Fixed(1),
                    condition: None,
                    extra_counters: Vec::new(),
                }),
            );
        }
        // CR 601.2i — the spell, on the stack since 601.2a, becomes cast.
        let mut receipt = payment.receipt;
        receipt.finish_hand_exiles(|object| self.state.zones.successor(object));
        let spell = self.announced_spell_mut(object)?;
        if let Some(keyword) = keyword {
            receipt.cast_with(keyword);
        }
        let paid = u32::from(receipt.total());
        let targets = spell.answers.chosen.clone();
        spell.spent = receipt;
        // CR 601.2i: judged now, after costs were paid, and kept (CR 608.2h).
        let card = &self.state[object];
        let face = cast.spell(card);
        if !face.spell_effects.is_empty() {
            let condition = self.capture_cast_condition(object, player, face)?;
            if condition.met() {
                self.announced_spell_mut(object)?.bound.cast_conditions = condition;
            }
        }
        let history = self.state.record_players(
            player,
            &[
                PlayerHistoryFact::Warped,
                PlayerHistoryFact::ManaSpentCasting,
            ],
        );
        history.warped_this_turn |= warped;
        let total = &mut history.mana_spent_casting;
        let spend_before = *total;
        *total = total.saturating_add(paid);
        let spend_after = *total;
        self.emit(GameEvent::SpellCast {
            caster: player,
            spend_before,
            spend_after,
            object_id: object,
            targets: targets.clone(),
        });
        if let Some(origin) = exiled {
            self.emit_trigger_event(GameEvent::ExiledCardPlayed {
                player,
                exiled: origin.object,
            });
        }
        self.emit_announcement_targets(&targets, Target::StackSpell(object), player);
        self.complete_announcement(Announcement::Spell);
        Ok(())
    }

    /// Each targeted permanent, player, or spell sees, once, the spell or
    /// ability that targeted it as that object is put on the stack (ward,
    /// CR 702.21).
    pub(crate) fn emit_targeted(
        &mut self,
        targets: &[Target],
        by: Target,
        by_controller: PlayerId,
    ) {
        let mut notified = std::collections::HashSet::new();
        for target in targets {
            if !notified.insert(*target) {
                continue;
            }
            match *target {
                Target::Permanent(permanent) => {
                    let prior_targeters = match self.permanent_object(permanent) {
                        Some(object)
                            if self
                                .pool_history_reads
                                .reads(HistoryMask::TARGETED_THIS_TURN) =>
                        {
                            self.state.record_targeted(object, by_controller)
                        }
                        _ => 0,
                    };
                    self.emit(GameEvent::PermanentTargeted {
                        permanent,
                        by,
                        by_controller,
                        prior_targeters,
                    })
                }
                Target::Player(player) => self.emit(GameEvent::PlayerTargeted {
                    player,
                    by,
                    by_controller,
                }),
                Target::StackSpell(spell) => self.emit(GameEvent::SpellTargeted {
                    spell,
                    by,
                    by_controller,
                }),
                _ => {}
            }
        }
    }

    pub(crate) fn activate_ability_action(
        &mut self,
        player: PlayerId,
        permanent_id: PermanentId,
        ability_index: usize,
    ) -> Result<(), AgentError> {
        if self.state.priority.holder != player {
            return Err(AgentError("player does not have priority".to_string()));
        }
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return Err(AgentError("source permanent does not exist".to_string()));
        };
        if self.state.zones.zone_of(permanent.object) != Some(ZoneType::Battlefield) {
            return Err(AgentError(
                "source permanent must be on battlefield".to_string(),
            ));
        }

        let view = self.characteristics(permanent_id);
        let Some(ability) = view.activated_abilities.get(ability_index) else {
            return Err(AgentError("invalid ability index".to_string()));
        };
        // CR 602.2: only "any player may activate" abilities leave the source's
        // controller; the activator controls the ability and pays its costs.
        if permanent.controller != player && !ability.restrictions.any_player_may_activate {
            return Err(AgentError(
                "source permanent is not controlled by player".to_string(),
            ));
        }

        if ability.zone != ActivationZone::Battlefield {
            return Err(AgentError(
                "ability does not function on the battlefield".into(),
            ));
        }
        if self.activation_locked(player, permanent.object, ability) {
            return Err(AgentError(
                "its activated abilities can't be activated".into(),
            ));
        }
        let inline = ability.pays_inline();
        if inline && !ability.restrictions.requires_priority() {
            return self.activate_mana_ability(player, permanent_id, ability_index);
        }
        self.check_loyalty_timing(player, permanent_id, ability)?;
        self.check_activation_terms(player, permanent.object, ability)?;
        if !self.activation_costs_payable(player, permanent.object, ability) {
            return Err(AgentError("cannot pay activation costs".into()));
        }
        if !self.can_pay_ability_counters(player, permanent_id, ability) {
            return Err(AgentError("cannot pay counter cost".into()));
        }
        if self.activation_used(permanent, ability, self.activation_limits(player)) {
            return Err(AgentError("ability was already activated".into()));
        }
        if ability.taps_source() && !self.permanent_can_pay_tap_cost(permanent_id) {
            return Err(AgentError("source cannot tap".into()));
        }
        if !self.can_pay_grantor(player, ability) {
            return Err(AgentError("grantor cost cannot be paid".into()));
        }
        if inline {
            if !self.has_priority(player)
                || self.is_phased_out(permanent_id)
                || !self.activation_payable(
                    player,
                    ActivationSource::Permanent(permanent_id),
                    ability_index,
                    ability,
                    ability.x_min,
                )
            {
                return Err(AgentError("illegal priority mana activation".into()));
            }
            return self.start_mana_ability(player, permanent_id, ability_index);
        }
        let copiable_ability = ability
            .effects
            .all_effects()
            .any(Effect::retains_copy_ability)
            .then(|| {
                // Payment can change the board. Bind the unpriced layer view
                // alongside the finalized ability at announcement.
                let raw = self.layer_view(permanent_id);
                copiable_activation(&raw.activated_abilities[ability_index])
            });
        self.announce(Announcement::Ability, |game| {
            if ability.announces_x() {
                if game
                    .legal_activation_x_values(
                        player,
                        ActivationSource::Permanent(permanent_id),
                        ability_index,
                        ability,
                    )
                    .next()
                    .is_none()
                {
                    return Err(AgentError("no payable value of X".into()));
                }
                game.record_exhaust_start(player, ability);
                game.pending_choice = Some(PendingChoice::ActivationX {
                    player,
                    source: ActivationSource::Permanent(permanent_id),
                    ability_index,
                    ability: Box::new(ability.clone()),
                    copiable_ability,
                });
                return Ok(());
            }
            if ability.tap_power().is_some_and(|(power, toward)| {
                game.crew_power_available(player, permanent_id, toward) < i64::from(power)
            }) {
                return Err(AgentError("not enough power to crew or saddle".into()));
            }
            let source = ActivationSource::Permanent(permanent_id);
            if ability.restrictions.exhaust
                && (!game.activation_payable(player, source, ability_index, ability, 0)
                    || !game.activation_targets_available(
                        player,
                        source,
                        ability_index,
                        ability,
                        0,
                        &mut None,
                    ))
            {
                return Err(AgentError("exhaust activation cannot be completed".into()));
            }
            game.record_exhaust_start(player, ability);
            game.begin_activation_hybrid(
                player,
                source,
                ability_index,
                Box::new(ability.clone()),
                copiable_ability,
                0,
                HybridAnnouncement::default(),
            )
        })
    }

    /// Whether `permanent` has used up `ability` (CR 602.5b).
    pub(crate) fn activation_used(
        &self,
        permanent: &Permanent,
        ability: &EffectiveActivation,
        limits: ActivationLimits,
    ) -> bool {
        let mut limits = limits;
        let key = self.activation_key(permanent, ability);
        // CR 606.3: the per-turn cap covers every loyalty ability the planeswalker
        // has; CR 607.5: an additive extra activation covers only printed ones.
        if ability.loyalty_cost().is_some() {
            let per_turn = self
                .state
                .permanent_of(permanent.object)
                .map_or(1, |id| {
                    self.loyalty_activations_per_turn(id, permanent.controller)
                })
                .saturating_sub(1);
            let extra = if matches!(key.set, AbilitySet::Printed(_)) {
                self.extra_loyalty_activations(permanent.object)
            } else {
                0
            };
            limits.extra_loyalty = per_turn.saturating_add(extra);
        }
        // CR 702.142a: only creatures get the extra boast activation.
        let extra_boast = ability.restrictions.boast
            && limits.extra_boast
            && self
                .state
                .permanent_of(permanent.object)
                .is_some_and(|id| self.characteristics(id).is_creature());
        let uses_allowed = 1 + u8::from(extra_boast);
        let used_this_turn =
            ability.restrictions.once_each_turn && self.once_each_turn_reached(key, uses_allowed);
        permanent.activation_used((key.set, key.slot), ability, limits, used_this_turn)
    }

    pub(crate) fn activation_key(
        &self,
        permanent: &Permanent,
        ability: &EffectiveActivation,
    ) -> AbilityKey {
        let face = self.state[permanent.object].definition_id;
        AbilityKey::for_activation(permanent.object, face, ability)
    }

    /// Record an activation against the ability's use limits. A source that
    /// left as a cost is a new object afterwards and records nothing.
    pub(crate) fn record_activation(
        &mut self,
        permanent_id: PermanentId,
        ability: &EffectiveActivation,
        chosen_modes: &[usize],
    ) {
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return;
        };
        let key = self.activation_key(permanent, ability);
        let identity = (key.set, key.slot);
        self.state
            .record_activation(permanent_id, identity, ability);
        if let Some(rule) = ability
            .effects
            .modes()
            .filter(|rule| rule.unchosen || rule.unchosen_this_turn)
        {
            for &mode in chosen_modes {
                self.state.record_chosen_mode(
                    permanent_id,
                    identity,
                    mode,
                    rule.unchosen_this_turn,
                );
            }
        }
        if ability.restrictions.once_each_turn {
            self.spend_once_each_turn(key);
        }
    }

    /// CR 702.177b checks the start of the announcement, before paying any costs.
    pub(super) fn record_exhaust_start(
        &mut self,
        player: PlayerId,
        ability: &ActivatedAbilityDefinition,
    ) {
        if ability.restrictions.exhaust {
            super::turn::saturating_bump(
                &mut self
                    .state
                    .record_player(player, PlayerHistoryFact::ExhaustActivations)
                    .exhaust_abilities_activated,
                1,
            );
        }
    }

    pub(super) fn can_pay_ability_counters(
        &self,
        player: PlayerId,
        permanent: PermanentId,
        ability: &ActivatedAbilityDefinition,
    ) -> bool {
        let adjustment = if let Some(loyalty) = ability.loyalty_cost() {
            let adjustment = self.loyalty_cost_adjustment(
                player,
                ActivationSource::Permanent(permanent),
                ability,
            );
            // CR 118.3, 606.4: a cost that puts loyalty counters on a
            // permanent that can't have them put on it can't be paid.
            if matches!(loyalty, crate::state::card::LoyaltyCost::Fixed(_))
                && loyalty.counter_change(0) + adjustment > 0
                && !self.can_have_counters_put_on(permanent)
            {
                return false;
            }
            adjustment
        } else {
            0
        };
        self.live_permanent(permanent)
            .can_pay_counters(ability, adjustment)
    }

    fn activation_x_bounds(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
    ) -> Option<RangeInclusive<i32>> {
        let permanent = match source {
            ActivationSource::Permanent(permanent) => permanent,
            // A card in hand or graveyard (cycling {X}) has no counters to
            // bound X; only its payable cost does.
            ActivationSource::Card(_) => {
                return Some(i32::from(ability.x_min)..=i32::from(u8::MAX));
            }
        };
        let source = self
            .state
            .permanents
            .get(permanent.0)
            .and_then(Option::as_ref)?;
        let mut least = i32::from(ability.x_min);
        let mut most = if ability.loyalty_cost() == Some(crate::state::card::LoyaltyCost::MinusX) {
            let adjustment = self.loyalty_cost_adjustment(
                player,
                ActivationSource::Permanent(permanent),
                ability,
            );
            // CR 118.3: a −X that would net counters onto a permanent that
            // can't have them can't be paid.
            if !self.can_have_counters_put_on(permanent) {
                least = least.max(adjustment);
            }
            source.counter_count(CounterKind::Loyalty) + adjustment
        } else if let Some((from, kind)) = ability.remove_counters_x() {
            let available = if from.is_you() {
                self.state.players[player.0].counters.get(kind)
            } else {
                source.counter_count(kind)
            };
            ability
                .costs
                .iter()
                .fold(available, |left, cost| match cost {
                    PaymentCost::RemoveCounters {
                        from: payer,
                        kind: Some(fixed),
                        count,
                    } if payer == from && *fixed == kind => left.saturating_sub(i32::from(*count)),
                    _ => left,
                })
                .clamp(0, i32::from(u16::MAX))
        } else if let Some(tap) = ability.tap_x() {
            // The most that could be tapped; the announced ability's payment
            // then decides how many the rest of the cost leaves free.
            let asker = Asker::if_present(self.permanent_object(permanent));
            self.tap_cost_candidates(player, tap, asker, Some(permanent))
                .count() as i32
        } else if ability.sacrifices_mana_value_x() {
            self.state
                .permanents
                .iter()
                .enumerate()
                .filter(|(_, slot)| {
                    slot.as_ref()
                        .is_some_and(|permanent| permanent.controller == player)
                })
                .map(|(index, _)| self.permanent_mana_value(PermanentId(index)))
                .max()?
        } else if let Some((predicate, another)) = ability.exile_total_mana_value_x() {
            self.cost_candidates(player, How::Exiled, predicate, Asker::Source(source.object))
                .filter(|&id| !another || id != permanent)
                .filter_map(|id| self.permanent_object(id))
                .map(|object| self.object_mana_value(object))
                .fold(0u8, u8::saturating_add)
                .into()
        } else if ability.discards_x() {
            self.state.zones.zone_objects(ZoneType::Hand, player).len() as i32
        } else if let Some(predicate) = ability.exile_from_graveyard_x() {
            let source_object = self.permanent_object(permanent);
            self.graveyard_exile_matches(player, source_object, None, predicate)
                .count() as i32
        } else {
            i32::from(u8::MAX)
        };
        if ability.mana_cost.x > 0 {
            most = most.min(i32::from(u8::MAX));
        } else if (ability.mana_cost.mana_value > 0
            || ability.waterbend
            || ability.tap_creatures_for_mana
            || ability.life_cost() > 0
            || ability.sacrifice().is_some()
            || ability.chosen_tap().is_some())
            && !self.activation_payable(
                player,
                ActivationSource::Permanent(permanent),
                ability_index,
                ability,
                0,
            )
        {
            return None;
        }
        (least <= most).then_some(least..=most)
    }

    /// Payability is monotone in mana X, but target requirements can leave gaps.
    fn legal_activation_announcements<'a>(
        &'a self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &'a EffectiveActivation,
        candidates: RangeInclusive<i32>,
    ) -> impl Iterator<Item = (i32, Cow<'a, EffectiveActivation>)> + 'a {
        let range = self
            .activation_x_bounds(player, source, ability_index, ability)
            .and_then(|bounds| {
                let first = (*bounds.start()).max(*candidates.start());
                let last = (*bounds.end()).min(*candidates.end());
                (first <= last).then_some(first..=last)
            });
        let has_targets = ability.effects.modes().is_some() || ability.has_target_requirements();
        let board = (range.is_some() && ability.mana_cost.x > 0).then(|| self.layer_board());
        let exile = ability.exile_total_mana_value_x().is_some();
        let gaps = ability.sacrifices_mana_value_x() || exile;
        let totals = range
            .as_ref()
            .filter(|r| exile && r.start() != r.end())
            .and_then(|r| {
                self.exile_activation_totals(
                    player,
                    source,
                    ability_index,
                    ability,
                    u8::try_from(*r.end()).ok()?,
                )
            });
        range
            .into_iter()
            .flatten()
            .map(move |x| {
                let counted = ability.with_announced_x(x);
                let Some(board) = &board else {
                    let Some(counted) = counted else {
                        return Some((x, Cow::Borrowed(ability)));
                    };
                    let value = u8::try_from(x).unwrap_or(u8::MAX);
                    let check =
                        || self.activation_payable(player, source, ability_index, &counted, value);
                    let payable = if let Some(totals) = &totals {
                        let answer = totals(value);
                        debug_assert_eq!(answer, check(), "shared exile payment differs for X={x}");
                        answer
                    } else {
                        check()
                    };
                    return payable.then_some((x, Cow::Owned(counted)));
                };
                let mut announced = counted.unwrap_or_else(|| ability.clone());
                let cost = ability.mana_cost.with_x(x as u8);
                announced.mana_cost = match source {
                    ActivationSource::Permanent(id)
                        if cost.monocolored_hybrid().is_empty() && !ability.has_mode_costs() =>
                    {
                        self.price_activation_cost(board, id, ability, cost)
                    }
                    _ => cost,
                };
                let payable =
                    self.activation_payable(player, source, ability_index, &announced, x as u8);
                payable.then_some((x, Cow::Owned(announced)))
            })
            // Payability is monotone in every X but a mana value.
            .take_while(move |offer| gaps || offer.is_some())
            .flatten()
            .filter(move |(x, announced)| {
                !has_targets
                    || self.activation_targets_available(
                        player,
                        source,
                        ability_index,
                        announced,
                        *x,
                        &mut None,
                    )
            })
    }

    pub(super) fn legal_activation_x_values<'a>(
        &'a self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &'a EffectiveActivation,
    ) -> impl Iterator<Item = i32> + 'a {
        self.legal_activation_announcements(player, source, ability_index, ability, 0..=i32::MAX)
            .map(|(x, _)| x)
    }

    pub(crate) fn choose_activation_x_action(
        &mut self,
        player: PlayerId,
        x: usize,
    ) -> Result<(), AgentError> {
        let Some(PendingChoice::ActivationX {
            player: chooser,
            source,
            ability_index,
            ability,
            copiable_ability,
        }) = &self.pending_choice
        else {
            return Err(AgentError("no value of X is pending".into()));
        };
        let x = i32::try_from(x).map_err(|_| AgentError("illegal value of X".into()))?;
        if *chooser != player {
            return Err(AgentError("illegal value of X".into()));
        }
        let (_, announced) = self
            .legal_activation_announcements(player, *source, *ability_index, ability, x..=x)
            .next()
            .ok_or_else(|| AgentError("illegal value of X".into()))?;
        let ability = Box::new(announced.into_owned());
        let copiable_ability = copiable_ability.clone();
        let source = *source;
        let ability_index = *ability_index;
        self.pending_choice = None;
        if !ability.mana_cost.monocolored_hybrid().is_empty() {
            return self.begin_activation_hybrid(
                player,
                source,
                ability_index,
                ability,
                copiable_ability,
                x,
                HybridAnnouncement::default(),
            );
        }
        self.begin_activation_modes(player, source, ability_index, ability, copiable_ability, x)
    }

    /// Activate an ability of a card in `player`'s hand or graveyard. Only
    /// abilities printed for that zone function there (CR 113.6).
    pub(crate) fn activate_card_ability_action(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        ability_index: usize,
    ) -> Result<(), AgentError> {
        if self.state.priority.holder != player {
            return Err(AgentError("player does not have priority".to_string()));
        }
        let card = self
            .state
            .card_of(object)
            .ok_or_else(|| AgentError("activation source is not a card".into()))?;
        let ability = self
            .card_ability_in_zone(player, card, ability_index)
            .ok_or_else(|| AgentError("no ability of this card functions here".into()))?;
        // Off the battlefield the action slot is the list position.
        let ability = &EffectiveActivation::printed(ability_index, ability.into_owned());
        self.check_activation_terms(player, object, ability)?;
        if !self.activation_costs_payable(player, object, ability) {
            return Err(AgentError("cannot pay activation costs".into()));
        }
        if let Some(mana) = ability.hand_exile_mana().cloned() {
            if self.mana_float_mode(player).is_off() {
                return Err(AgentError("mana floats are disabled".into()));
            }
            self.exile_for_hand_mana(player, object, &mana)?;
            return self.resume_after_mana_production(player);
        }
        let copiable_ability = ability
            .effects
            .all_effects()
            .any(Effect::retains_copy_ability)
            .then(|| copiable_activation(ability));
        if ability.announces_x() {
            let source = ActivationSource::Card(card);
            let ability = ability.clone();
            return self.announce(Announcement::Ability, |game| {
                if game
                    .legal_activation_x_values(player, source, ability_index, &ability)
                    .next()
                    .is_none()
                {
                    return Err(AgentError("no payable value of X".into()));
                }
                game.record_exhaust_start(player, &ability);
                game.pending_choice = Some(PendingChoice::ActivationX {
                    player,
                    source,
                    ability_index,
                    ability: Box::new(ability),
                    copiable_ability,
                });
                Ok(())
            });
        }
        if !ability.mana_cost.monocolored_hybrid().is_empty() {
            let ability = Box::new(ability.clone());
            return self.announce(Announcement::Ability, |game| {
                game.record_exhaust_start(player, &ability);
                game.begin_activation_hybrid(
                    player,
                    ActivationSource::Card(card),
                    ability_index,
                    ability,
                    copiable_ability,
                    0,
                    HybridAnnouncement::default(),
                )
            });
        }
        let ability = Box::new(ability.clone());
        self.announce(Announcement::Ability, |game| {
            game.record_exhaust_start(player, &ability);
            game.begin_activation_modes(
                player,
                ActivationSource::Card(card),
                ability_index,
                ability,
                copiable_ability,
                0,
            )
        })
    }

    /// CR 605.3b: "Exile this card from your hand: Add {R}" is paid and
    /// resolved on activation. No stack object exists, so no player can
    /// respond, and the activating player keeps priority.
    pub(super) fn exile_for_hand_mana(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        mana: &crate::state::mana::Mana,
    ) -> Result<(), AgentError> {
        let origin = self.mana_origin(object);
        if self
            .latest_appearance(object)
            .and_then(|appearance| self.move_appearance(appearance, ZoneType::Exile))
            .is_none()
        {
            return Err(AgentError("cannot exile the source from hand".into()));
        }
        self.state.mana_pool_mut(player).add(mana, Some(origin));
        Ok(())
    }

    pub(super) fn check_loyalty_timing(
        &self,
        player: PlayerId,
        source: PermanentId,
        ability: &ActivatedAbilityDefinition,
    ) -> Result<(), AgentError> {
        if ability.loyalty_cost().is_some() && !self.can_cast_sorceries(player) {
            let instant_timing =
                self.player_effects(player)
                    .any(|record| match &record.modification {
                        Modification::LoyaltyAtInstantSpeed(predicate) => self
                            .permanent_matches_predicate(source, predicate, Asker::SourceNotKept),
                        _ => false,
                    })
                    || self.static_loyalty_at_instant_speed(player, source);
            if !instant_timing {
                return Err(AgentError(
                    "loyalty activation requires sorcery timing".into(),
                ));
            }
        }
        Ok(())
    }

    /// The turn and condition terms every activation shares, whatever
    /// its source, mana abilities included: the one authority for "activate
    /// only ..." restrictions (CR 602.5).
    pub(super) fn check_activation_terms(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: &ActivatedAbilityDefinition,
    ) -> Result<(), AgentError> {
        if ability.restrictions.own_turn_only && self.active_player() != player {
            return Err(AgentError("activation requires your turn".into()));
        }
        if ability.restrictions.sorcery_timing && !self.can_cast_sorceries(player) {
            return Err(AgentError("activation requires sorcery timing".into()));
        }
        if ability.restrictions.before_attackers && !self.state.turn.before_attackers_declared() {
            return Err(AgentError(
                "activation requires a time before attackers".into(),
            ));
        }
        // CR 702.49a: an unblocked attacker exists only once blockers are
        // declared (CR 509.1h), so ninjutsu waits for those steps.
        if ability.ninjutsu
            && !matches!(
                self.state.turn.current_step_kind(),
                StepKind::DeclareBlockers | StepKind::CombatDamage | StepKind::EndOfCombat
            )
        {
            return Err(AgentError("ninjutsu requires an unblocked attacker".into()));
        }
        if let Some(condition) = &ability.restrictions.condition {
            if !self.check_source_condition(condition, player, source) {
                return Err(AgentError("activation condition does not hold".into()));
            }
        }
        // CR 118.3: "sacrifice this" can't be paid by what can't be sacrificed.
        if ability.sacrifices_source()
            && self
                .state
                .permanent_of(source)
                .is_some_and(|id| !self.can_be_sacrificed(id))
        {
            return Err(AgentError("source can't be sacrificed".into()));
        }
        Ok(())
    }

    /// Index off-battlefield activations in order of the current face's abilities,
    /// continuous grants on this appearance, then static scavenge grants.
    pub(super) fn card_abilities(
        &self,
        object: ObjectId,
        scavenge_grants: usize,
    ) -> impl Iterator<Item = Cow<'_, ActivatedAbilityDefinition>> {
        let face = self.state[object].copiable_face();
        let scavenge_cost = (scavenge_grants > 0 && face.types.is_creature())
            .then_some(face.mana_cost.as_ref())
            .flatten();
        face.activated_abilities
            .iter()
            .chain(self.state.effects.card_abilities_on(object))
            .map(Cow::Borrowed)
            .chain(scavenge_cost.into_iter().flat_map(move |cost| {
                (0..scavenge_grants).map(move |_| {
                    // A missing cost is unpayable (CR 118.6). X is zero (CR 107.3b).
                    Cow::Owned(ActivatedAbilityDefinition::scavenge(cost.with_x(0)))
                })
            }))
    }

    /// The ability at `ability_index` of `card` when the card is in the
    /// zone of `player`'s that the ability functions from.
    pub(crate) fn card_ability_in_zone(
        &self,
        player: PlayerId,
        card: CardId,
        ability_index: usize,
    ) -> Option<Cow<'_, ActivatedAbilityDefinition>> {
        let object = self.state.object_of(card);
        let scavenge_grants = if self
            .state
            .zones
            .contains(object, ZoneType::Graveyard, player)
        {
            self.layer_board().play_rules[player.0].scavenge_grants
        } else {
            0
        };
        let ability = self
            .card_abilities(object, scavenge_grants)
            .nth(ability_index)?;
        if ability.zone == ActivationZone::Battlefield
            || !self
                .state
                .zones
                .contains(self.state.object_of(card), ability.zone.zone(), player)
            || self.activation_locked(player, object, &ability)
        {
            return None;
        }
        Some(ability)
    }

    /// Preview the program at the current payment point. Keep the announcement
    /// symbolic until mana abilities finish and the source pays (CR 601.2g–h).
    pub(crate) fn card_activation_effects<'a>(
        &self,
        object: ObjectId,
        ability: &'a ActivatedAbilityDefinition,
    ) -> Cow<'a, Program> {
        match self.scavenge_amount(object, ability) {
            Some(amount) => {
                Cow::Owned(ActivatedAbilityDefinition::scavenge_effects(amount.into()).into())
            }
            None => Cow::Borrowed(&ability.effects),
        }
    }

    /// The count both display and execution use if this card pays now (CR 702.97a, 107.1b).
    pub(super) fn scavenge_amount(
        &self,
        object: ObjectId,
        ability: &ActivatedAbilityDefinition,
    ) -> Option<i32> {
        ability.scavenge.then(|| self.object_pt(object).0.max(0))
    }

    pub(crate) fn card_activation_cost(
        &self,
        player: PlayerId,
        card: CardId,
        ability: &ActivatedAbilityDefinition,
    ) -> ManaCost {
        let definition = &self.state[self.state.object_of(card)];
        let mut cost = ability.mana_cost.clone();
        cost.purpose = SpendingContext::Activate {
            zone: ability.zone.zone(),
            source: SpendingObject::new(
                definition.subtypes.iter().copied(),
                definition.has_all_creature_types(),
                &definition.types,
                definition.color_bits() | self.global_added_colors(),
            ),
            equip: ability.equip,
        };
        self.price_card_activation_cost(player, self.state.object_of(card), ability, cost)
    }

    /// Cards and battlefield abilities with mode costs still carry their
    /// unmodified subtotal through announcement. Quote it for a probe or payment.
    pub(super) fn deferred_activation_cost(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability: &EffectiveActivation,
    ) -> Option<ManaCost> {
        match source {
            ActivationSource::Card(card) => Some(self.card_activation_cost(player, card, ability)),
            ActivationSource::Permanent(id) if ability.has_mode_costs() => {
                Some(self.price_activation_cost(
                    &self.layer_board(),
                    id,
                    ability,
                    ability.mana_cost.clone(),
                ))
            }
            ActivationSource::Permanent(_) => None,
        }
    }

    fn begin_activation_modes(
        &mut self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: Box<EffectiveActivation>,
        copiable_ability: Option<Arc<CopyException>>,
        x: i32,
    ) -> Result<(), AgentError> {
        let mut targeting = ActivatedTargeting {
            player,
            source,
            ability_index,
            ability,
            copiable_ability,
            x,
            bound: Default::default(),
            targets: Default::default(),
            spent: Default::default(),
        };
        if targeting.ability.effects.modes().is_none() {
            self.bind_activation(&mut targeting, None)?;
        }
        self.advance_activation_modes(targeting, false)
    }

    fn bind_activation(
        &self,
        targeting: &mut ActivatedTargeting,
        mode: Option<usize>,
    ) -> Result<(), AgentError> {
        let invalid = || AgentError("invalid activated program".into());
        if targeting.bound.segments().is_empty() {
            let object = self
                .activation_object(targeting.source)
                .ok_or_else(|| AgentError("missing activation source".into()))?;
            targeting.bound = BoundProgram::activation(
                self.state[object].copiable_face(),
                targeting.ability_index,
                &targeting.ability.effects,
                mode.as_slice(),
            )
            .ok_or_else(invalid)?;
        } else if let Some(mode) = mode {
            targeting.bound.append_mode(mode).ok_or_else(invalid)?;
        }
        Ok(())
    }

    pub(super) fn activation_mode_selection(
        &self,
        player: PlayerId,
        source: ActivationSource,
        index: usize,
        ability: &EffectiveActivation,
        x: i32,
        chosen: &[usize],
    ) -> ModeSelection {
        let Some(rule) = ability.effects.modes() else {
            return ModeSelection::Complete;
        };
        let subtotal_for = |mode: usize| {
            let mut subtotal = Cow::Borrowed(ability);
            if let Some(cost) = rule.costs.get(mode) {
                subtotal.to_mut().mana_cost = ability.mana_cost.plus(cost);
            }
            subtotal
        };
        let mut selection = self.mode_selection(player, rule, chosen, x, 0, 0, false, |mode| {
            if let ActivationSource::Permanent(id) = source {
                if rule.unchosen || rule.unchosen_this_turn {
                    let permanent = self.live_permanent(id);
                    let key = self.activation_key(permanent, ability);
                    if permanent.has_chosen_mode((key.set, key.slot), mode) {
                        return false;
                    }
                }
            }
            let mut next = smallvec::SmallVec::<[usize; 4]>::from_slice(chosen);
            next.push(mode);
            let mut subtotal = subtotal_for(mode);
            if self.activation_priced_by_targets(player, ability) {
                if let Some(cost) = self.deferred_activation_cost(player, source, &subtotal) {
                    subtotal.to_mut().mana_cost = cost;
                }
            } else if !rule.costs.is_empty()
                && !self.activation_payable(player, source, index, &subtotal, x as u8)
            {
                return false;
            }
            self.activation_selection_available(
                player, source, index, &subtotal, x, &next, &mut None,
            )
        });
        // Counting individually affordable bullets cannot prove a joint payment.
        // Check only prefixes that still require another pick, after the shared
        // selector has removed picks with too few remaining bullets.
        if !rule.costs.is_empty() && rule.min > chosen.len() + 1 {
            if let ModeSelection::Choose(actions) = &mut selection {
                actions.retain(|action| {
                    let Action::ChooseMode { mode, .. } = action else {
                        return true;
                    };
                    let mut next = chosen.to_vec();
                    next.push(*mode);
                    let subtotal = subtotal_for(*mode);
                    !matches!(
                        self.activation_mode_selection(player, source, index, &subtotal, x, &next),
                        ModeSelection::Impossible
                    )
                });
                if actions.is_empty() {
                    return ModeSelection::Impossible;
                }
            }
        }
        selection
    }

    pub(super) fn activation_mode_action(&mut self, action: &Action) -> Result<(), AgentError> {
        let Some(PendingChoice::ActivationMode(t)) = &self.pending_choice else {
            return Err(AgentError("no activation modes pending".into()));
        };
        let selection = self.activation_mode_selection(
            t.player,
            t.source,
            t.ability_index,
            &t.ability,
            t.x,
            &t.bound.chosen_modes(),
        );
        if !matches!(selection, ModeSelection::Choose(actions) if actions.contains(action)) {
            return Err(AgentError("illegal activation mode".into()));
        }
        let Some(PendingChoice::ActivationMode(mut t)) = self.pending_choice.take() else {
            unreachable!()
        };
        if let Action::ChooseMode { mode, .. } = action {
            self.bind_activation(&mut t, Some(*mode))?;
            if let Some(cost) = t.ability.effects.modes().and_then(|r| r.costs.get(*mode)) {
                t.ability.mana_cost = t.ability.mana_cost.plus(cost);
            }
        }
        self.advance_activation_modes(t, matches!(action, Action::Decline { .. }))
    }

    fn advance_activation_modes(
        &mut self,
        mut t: ActivatedTargeting,
        declined: bool,
    ) -> Result<(), AgentError> {
        let modes = t.bound.chosen_modes();
        if !declined {
            match self.activation_mode_selection(
                t.player,
                t.source,
                t.ability_index,
                &t.ability,
                t.x,
                &modes,
            ) {
                ModeSelection::Choose(_) => {
                    self.pending_choice = Some(PendingChoice::ActivationMode(t));
                    return Ok(());
                }
                ModeSelection::Impossible => {
                    return Err(AgentError("no legal activation modes".into()));
                }
                ModeSelection::Complete => {}
            }
        }
        if let Some(cost) = self.deferred_activation_cost(t.player, t.source, &t.ability) {
            t.ability.mana_cost = cost;
        }
        self.finish_mode_choice(t.player, None, modes.len());
        self.begin_activation_targets(t)
    }

    pub(crate) fn activation_object(&self, source: ActivationSource) -> Option<ObjectId> {
        match source {
            ActivationSource::Permanent(permanent) => self.permanent_object(permanent),
            ActivationSource::Card(card) => Some(self.state.object_of(card)),
        }
    }

    pub(super) fn pay_activation(
        &mut self,
        targeting: ActivatedTargeting,
    ) -> Result<(), AgentError> {
        let answers = targeting.targets.answers;
        self.begin_payment_pinning(
            targeting.player,
            Operation::Activation {
                source: targeting.source,
                ability_index: targeting.ability_index,
                bound: targeting.bound,
                ability: targeting.ability,
                copiable_ability: targeting.copiable_ability,
                answers,
                x: targeting.x,
            },
            targeting.spent.paid_as(How::Unattached).next(),
        )
    }

    /// Put the announced ability into stack form before the source pays its
    /// own costs. Frame completion puts it on the stack.
    pub(super) fn prepare_activated_ability(
        &mut self,
        player: PlayerId,
        permanent_id: PermanentId,
        ability_index: usize,
        ability: EffectiveActivation,
        bound: BoundProgram,
        x: i32,
        tap: bool,
    ) -> Result<ActivatedAbilityOnStack, AgentError> {
        // CR 602.2a, 113.7a: the ability exists apart from its source, so a
        // source that left the battlefield while mana was paid (sacrificed to
        // another mana ability) still stacks the ability from its last known
        // information. A tap cost cannot be paid by a source that is gone.
        let (source_object, source_transforms, source_definition_id, inherited_from) =
            match self.permanent_object(permanent_id) {
                Some(source_object) => (
                    source_object,
                    self.live_permanent(permanent_id).transforms,
                    self.state[source_object].definition_id,
                    self.inherited_definition_id(permanent_id),
                ),
                None => {
                    let lki = self
                        .departed_permanent_lki(permanent_id)
                        .filter(|_| !tap)
                        .ok_or_else(|| AgentError("source permanent does not exist".into()))?;
                    (
                        lki.object,
                        lki.transforms,
                        lki.definition_id,
                        lki.inherited_from,
                    )
                }
            };
        let program = !self.activation_catalog_program(
            source_object,
            source_definition_id,
            inherited_from,
            ability_index,
            ability.acquired,
            &ability.effects,
        );
        if tap {
            if !self.permanent_can_pay_tap_cost(permanent_id) {
                return Err(AgentError("source cannot pay tap cost".into()));
            }
            self.tap_permanent(permanent_id, false, Some(player));
        }
        self.record_activation(permanent_id, &ability, &bound.chosen_modes());

        let id = self.state.id_gen_mut().next_id();
        self.coverage_activated(id, source_object, ability_index, &ability);
        Ok(ActivatedAbilityOnStack {
            answers: TargetAnswers::default(),
            copiable_ability: None,
            cant_be_copied: ability.cant_be_copied,
            bound,
            program,
            source_transforms,
            inherited_from,
            id,
            controller: player,
            source_definition_id,
            source_object,
            ability_index,
            attached: self.state.permanents[permanent_id]
                .as_ref()
                .and_then(|p| p.attached_object()),
            x,
            loyalty_change: None,
            linked_set: ability.linked_set,
            acquired: ability.acquired,
            paid: PaymentReceipt::default(),
        })
    }

    /// Prepare the announced off-battlefield ability. Frame completion binds the
    /// post-cost source identity (CR 602.2b, 113.7a) before putting the
    /// ability on the stack.
    pub(super) fn prepare_card_activated_ability(
        &mut self,
        player: PlayerId,
        card: CardId,
        ability_index: usize,
        ability: EffectiveActivation,
        bound: BoundProgram,
        receipt: &PaymentReceipt,
        x: i32,
    ) -> Result<ActivatedAbilityOnStack, AgentError> {
        if !self
            .state
            .zones
            .contains(self.state.object_of(card), ability.zone.zone(), player)
            && !receipt
                .paid_as(How::Discarded)
                .any(|object| object == self.state.object_of(card))
        {
            return Err(AgentError("activation source left its zone".into()));
        }
        // The completion replaces this identity after a discard cost commits.
        let source_object = self
            .state
            .live(self.state.object_of(card))
            .ok_or_else(|| AgentError("missing activation source identity".into()))?;
        let source_definition_id = self.state[self.state.object_of(card)].definition_id;
        // CR 602.2a: a card still in its hand after costs is revealed as its
        // ability goes on the stack (ninjutsu, CR 702.49a, returns it there).
        let object = self.state.object_of(card);
        if ability.zone.zone() == ZoneType::Hand
            && self.state.zones.contains(object, ZoneType::Hand, player)
        {
            self.reveal_hand_cards(player, &[object]);
        }
        let id = self.state.id_gen_mut().next_id();
        self.coverage_activated(id, source_object, ability_index, &ability);
        let effects = self.card_activation_effects(object, &ability);
        let program = !self.activation_catalog_program(
            source_object,
            source_definition_id,
            None,
            ability_index,
            None,
            &effects,
        );
        // Scavenge reads power after mana abilities finish (CR 702.97a).
        let bound = match effects {
            Cow::Borrowed(_) => bound,
            Cow::Owned(effects) => BoundProgram::captured(effects, &[])
                .ok_or_else(|| AgentError("invalid scavenge program".into()))?,
        };
        Ok(ActivatedAbilityOnStack {
            answers: TargetAnswers::default(),
            copiable_ability: None,
            cant_be_copied: ability.ability.cant_be_copied,
            bound,
            program,
            source_transforms: 0,
            inherited_from: None,
            id,
            controller: player,
            source_definition_id,
            source_object,
            ability_index,
            attached: None,
            x,
            loyalty_change: None,
            linked_set: ability.linked_set,
            acquired: None,
            paid: PaymentReceipt::default(),
        })
    }

    /// Legal targets for one targeting requirement of `object` with already
    /// resolved `face`. The casting card has left its origin and cannot target itself.
    pub(crate) fn legal_spell_targets<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        face: &PrintedCharacteristics,
        requirement: &'a TargetRequirement,
    ) -> impl Iterator<Item = Target> + 'a {
        self.targets_for_characteristics(
            requirement,
            Some(AbilitySource::new(object, None)),
            None,
            self.spell_targeting_source(player, face),
            0,
            PaymentReceipt::none(),
            false,
            None,
            None,
        )
        .filter(move |target| {
            !matches!(target,
                Target::StackSpell(id) | Target::GraveyardCard(id) | Target::ExiledCard(id)
                    if *id == object
            )
        })
    }
}

#[cfg(test)]
#[test]
fn play_routes_match_each_exile_appearance_in_permission_order() {
    use crate::flow::trigger::ExileReturn;
    use crate::state::{ability::Actor, permission::PlayDuration, player::PlayerConfig};

    let player = PlayerId(0);
    let name = "Intrepid Paleontologist";
    let deck = [(name.into(), 3), ("Hulking Raptor".into(), 37)].into();
    let mut game = Game::new(
        vec![
            PlayerConfig::new("a", deck),
            PlayerConfig::new("b", [("Mountain".into(), 40)].into()),
        ],
        244,
        true,
    );
    game.keep_opening_hands();
    for _ in 0..3 {
        game.scenario_force_battlefield(player, name, true).unwrap();
    }
    let old = game.layer_board().play_rules[0].play_permissions[2].source;
    game.move_object(old, ZoneType::Hand);
    game.scenario_force_battlefield(player, name, true).unwrap();

    let hand = game.state.zones.zone_objects(ZoneType::Hand, player);
    let (first, second) = (hand[0], hand[1]);
    let card = game.move_object(first, ZoneType::Exile);
    let other = game.move_object(second, ZoneType::Exile);
    game.state.cast_permissions.grant(PlayGrant::new(
        card,
        player,
        PlayDuration::ThisTurn,
        PlayTerms::default(),
    ));

    let mut rules = game.layer_board().play_rules[0].clone();
    let [a, b, returned] = rules.play_permissions.as_slice() else {
        panic!("expected three Paleontologists")
    };
    assert_eq!(old.slot(), returned.source.slot());
    assert_ne!(old, returned.source);
    let turn = game.state.turn.turn_number;
    let printed = game.printed_ability_set(a.source);
    let different = game.printed_ability_set(card);
    // Reverse link order, with a prior turn and a different ability set
    // on the same source. Neither can satisfy a this-turn printed link.
    for (source, ability_set, exiled_object, turn) in [
        (b.source, printed, card, turn),
        (a.source, printed, other, turn),
        (old, printed, card, turn),
        (a.source, different, card, turn),
        (a.source, printed, card, turn - 1),
    ] {
        game.state.exile_links_mut().push(ExileLink {
            source,
            ability_set,
            exiled_object,
            turn,
            returns: ExileReturn::Never,
        });
    }
    for this_turn in [false, true] {
        for entry in &mut rules.play_permissions {
            Arc::make_mut(&mut entry.ability).from = PlayScope::ExiledWithSource {
                owner: Actor::You,
                this_turn,
            };
        }
        for object in [card, other] {
            let mut expected: Vec<_> = game
                .issued_grants(object)
                .map(|grant| PlayRoute::Grant(grant.key))
                .collect();
            for entry in &rules.play_permissions {
                let linked = game.linked_to_printed(entry.source);
                if game.state.exile_links.iter().any(|link| {
                    link.exiled_object == object
                        && link.linked_source() == linked
                        && (!this_turn || link.turn == turn)
                }) {
                    expected.push(entry.route(None));
                }
            }
            let routes = game.play_routes(
                player,
                object,
                SpellProfile::Front,
                Some(ZoneType::Exile),
                &rules,
                game.issued_grants(object),
            );
            assert_eq!(
                routes.iter().map(|(route, _)| *route).collect::<Vec<_>>(),
                expected
            );
        }
    }
}

#[cfg(test)]
mod alternative_cost_tests {
    use super::*;
    use crate::state::card::TextSwap;

    const ALL: [CastAlternative; 8] = [
        CastAlternative::Discard,
        CastAlternative::PayCountersManaValue(CounterKind::Energy),
        CastAlternative::Free,
        CastAlternative::Permission,
        CastAlternative::Warp,
        CastAlternative::TextSwap(TextSwap::Cleave),
        CastAlternative::FaceDown,
        CastAlternative::Cost(0),
    ];

    #[test]
    fn play_cost_screen_matches_cast_construction() {
        use SpellProfile::*;
        for cost in [
            PlayCost::Normal,
            PlayCost::OwnManaCost,
            PlayCost::WithoutPayingManaCost,
            PlayCost::Mana(ManaCost::default()),
            PlayCost::Miracle(ManaCost::default()),
            PlayCost::Sneak(None),
            PlayCost::Sneak(Some(ManaCost::default())),
            PlayCost::WaterbendManaValue,
            PlayCost::Foretell,
            PlayCost::PayLifeManaValue,
            PlayCost::BeamMeUp(ManaCost::default()),
            PlayCost::GrantedBeamMeUp,
            PlayCost::PayCountersManaValue(CounterKind::Energy),
        ] {
            let terms = PlayTerms {
                cost,
                ..Default::default()
            };
            for profile in [
                Front,
                Adventure,
                Omen,
                BackFace,
                Swapped(TextSwap::Cleave),
                Swapped(TextSwap::Overload),
                Swapped(TextSwap::Bestow),
                FaceDown,
                SplitLeft,
                SplitRight,
                SplitFused,
                Prototype,
            ] {
                assert_eq!(
                    Game::play_cost_permits_profile(profile, &terms.cost),
                    Game::play_terms_cast(profile, Some(&terms)).is_some(),
                    "{profile:?} with {:?}",
                    terms.cost
                );
            }
        }
    }

    #[test]
    fn a_cast_takes_at_most_one_alternative_cost() {
        for first in ALL {
            let cast = CastChoices::default().choose_alternative(first).unwrap();
            for second in ALL {
                assert!(
                    cast.clone().choose_alternative(second).is_none(),
                    "{first:?} {second:?}"
                );
            }
        }
        assert!(CastChoices::default()
            .without_mana_cost()
            .and_then(|cast| cast.with_profile(SpellProfile::Swapped(TextSwap::Cleave)))
            .is_none());
        assert!(CastChoices::default()
            .without_mana_cost()
            .unwrap()
            .with_profile(SpellProfile::Swapped(TextSwap::Cleave))
            .is_none());
    }

    #[test]
    fn answering_yes_to_a_second_alternative_is_an_error() {
        let cast = CastChoices::default()
            .choose_alternative(CastAlternative::Permission)
            .unwrap();
        assert!(cast.clone().answer_alternative(0, true).is_err());
        let (declined, next) = cast.clone().answer_alternative(0, false).unwrap();
        assert_eq!(declined, cast);
        assert_eq!(next, CastChoiceStep::Alternative(1));
    }

    #[test]
    fn taking_an_alternative_never_marks_a_spell_kicked() {
        for alternative in ALL {
            let cast = CastChoices::default()
                .choose_alternative(alternative)
                .unwrap();
            assert!(
                !cast.announced_costs.has_optional_additional_cost(),
                "{alternative:?}"
            );
        }
        let (cast, next) = CastChoices::default().answer_alternative(2, true).unwrap();
        assert_eq!(cast.alternative, Some(CastAlternative::Cost(2)));
        assert!(!cast.announced_costs.has_optional_additional_cost());
        assert_eq!(next, CastChoiceStep::Additional(0));
    }

    fn each_additional_cost() -> Vec<AdditionalCost> {
        use crate::state::ability::PaymentCost;
        let mana = || ManaCost::default().with_generic(1);
        vec![
            AdditionalCost::Pay(PaymentCost::Life(1)),
            AdditionalCost::Kicker(PaymentCost::Mana(mana())),
            AdditionalCost::Optional(PaymentCost::waterbend(2)),
            AdditionalCost::Optional(PaymentCost::teamwork(4)),
            AdditionalCost::Bargain,
            AdditionalCost::Gift(crate::state::card::GiftKind::Treasure),
            AdditionalCost::FlashSurcharge(PaymentCost::Mana(mana())),
            AdditionalCost::Replicate(mana()),
            AdditionalCost::Multikicker(PaymentCost::Mana(mana())),
            AdditionalCost::Squad(PaymentCost::Mana(mana())),
            AdditionalCost::Entwine(PaymentCost::Mana(mana())),
            AdditionalCost::Buyback(PaymentCost::Mana(mana())),
        ]
    }

    #[test]
    fn buyback_is_an_optional_payment_copied_without_marking_kicked() {
        use crate::state::ability::PaymentCost;
        let cost = AdditionalCost::Buyback(PaymentCost::Mana(ManaCost::default().with_generic(2)));
        assert!(cost.is_cast_choice() && cost.may_spend_mana());
        let cast = CastChoices::default();
        assert!(!cast.announced_costs.was_buyback_paid());
        let paid = cast.with_additional((0, &cost)).announced_costs;
        assert!(paid.was_buyback_paid());
        assert!(!paid.has_optional_additional_cost());
        assert!(paid.for_copy().was_buyback_paid());
    }

    #[test]
    fn announced_costs_keep_promises_distinct_from_payment_and_replicate() {
        use crate::state::{card::GiftKind, stack_object::AnnouncedCosts};
        assert_eq!(std::mem::size_of::<AnnouncedCosts>(), 8);
        let mut costs = AnnouncedCosts::NONE;
        let replicate = AdditionalCost::Replicate(ManaCost::default().with_generic(1));
        costs.record_additional(3, &replicate, 0);
        assert_eq!(costs, AnnouncedCosts::NONE);
        costs.record_additional(1, &AdditionalCost::Bargain, 1);
        assert!(costs.paid_count(AdditionalCostKind::Bargain) > 0);
        assert_eq!(costs.gift_promised(), None);
        costs.record_additional(2, &AdditionalCost::Gift(GiftKind::Treasure), 1);
        assert_eq!(costs.gift_promised(), Some(GiftKind::Treasure));
        assert!(!costs.was_kicked());
        assert!(!costs.was_optional_paid());
        let copy = costs.for_copy();
        costs.record_additional(3, &replicate, 3);
        costs.record_additional(3, &replicate, 2);
        assert_eq!(costs.replicate_count(), 2);
        assert_eq!(copy.replicate_count(), 0);
        costs.record_additional(3, &replicate, 0);
        assert_eq!(copy, costs);
    }

    #[test]
    fn a_cost_marks_kicked_exactly_when_answering_yes_marks_the_cast() {
        for cost in each_additional_cost() {
            let cast = CastChoices::default().with_additional((0, &cost));
            assert_eq!(
                cost.marks_kicked(),
                cast.announced_costs.has_optional_additional_cost(),
                "{cost:?}"
            );
            assert_eq!(
                cost.kicked_words().is_some(),
                cost.marks_kicked(),
                "{cost:?}"
            );
            if cost.tail_choice_rank().is_some() {
                assert!(cost.is_cast_choice(), "{cost:?}");
            }
        }
    }

    #[test]
    fn the_cost_a_reader_names_for_kicked_skips_costs_that_do_not_set_it() {
        use crate::state::ability::PaymentCost;
        let kicker = AdditionalCost::Kicker(PaymentCost::Mana(ManaCost::default()));
        for shadow in [
            AdditionalCost::FlashSurcharge(PaymentCost::Mana(ManaCost::default())),
            AdditionalCost::Replicate(ManaCost::default()),
        ] {
            let card = PrintedCharacteristics {
                additional_costs: vec![shadow.clone(), kicker.clone()],
                ..Default::default()
            };
            assert_eq!(card.kicked_cost(), Some(&kicker), "{shadow:?}");
            assert!(card.has_cast_choice());
        }
    }
}
