use super::cost_modification::DisguiseCounts;
use super::effects::ActivationLock;
use crate::flow::view::View;
use crate::state::card::NameFilter;
use crate::state::permanent::RoomDoor;
use crate::state::permission::{LeaveStack, PlayCost, PlayKeyword, PlayScope};
// action.rs
// Player action computation and action space construction.

use crate::agent::ability_description::{
    activated_ability_description, capitalized, cost_description, counter_description,
    effects_description, effects_description_for, flash_surcharge_description,
    mana_choices_description, mana_description, paid_object_verb, payment_description,
    predicate_description, printed_cost_description, program_description,
    token_creation_description, with_indefinite_article, zone_phrase, zone_word,
    TriggerDescriptions,
};
use crate::flow::decision_group::LibraryEnd as OrderedEnd;
use crate::flow::play::CastCostPrompt;
use crate::state::ability::LibraryEnd;

use crate::cards::names::NameOption;
use smallvec::SmallVec;

use crate::{
    agent::action::{Action, ActionSpace, ActionSpaceKind, AgentError},
    cards::content_pack::{default_content_pack, spell_face},
    fast_hash::FastHashMap,
    flow::{
        cast_permission::{PlayGrant, PlayRoute},
        decision::{Decision, PaymentXKind},
        game::{ActivationSource, CastChoices, Game, PendingChoice},
        mana::scale_mana_choices,
        payment::{BeholdTypeOption, CostComponent, LifePayment, Operation, Payment, TapPayment},
        statics::{CastProhibition, LayerBoard, PlayerPlayRules},
        trigger::PendingTrigger,
    },
    state::{
        ability::{Effect, EffectValue, PaymentCost},
        card::{
            ActivationZone, AdditionalCost, AlternativeCost, EffectiveActivation,
            PrintedCharacteristics, SpellProfile, StaticAbility,
        },
        game_object::{CardId, ObjectId, PermanentId, PlayerId, PublicId, Target},
        mana::{ManaCost, SpendingContext},
        payment::Toward,
        player::ManaFloats,
        zone::ZoneType,
    },
};

/// First visit wins across exact grants and static permissions. Only one
/// generation of an object slot can be live in exile (CR 400.7).
#[derive(Default)]
struct ExilePlays {
    objects: SmallVec<[ObjectId; 16]>,
    slots: [u64; 4],
    overflow: std::collections::BTreeSet<ObjectId>,
}

impl ExilePlays {
    fn insert(&mut self, object: ObjectId) {
        let first = if let Some(word) = self.slots.get_mut(object.slot() / 64) {
            let mask = 1u64 << (object.slot() % 64);
            let first = *word & mask == 0;
            *word |= mask;
            first
        } else {
            self.overflow.insert(object)
        };
        if first {
            self.objects.push(object);
        }
    }
}

struct PriorityWindow<'a> {
    player: PlayerId,
    rules: &'a PlayerPlayRules,
    // Nonmana locks prohibit casts but leave land plays available.
    locked: bool,
    sorcery_timing: bool,
    hand_barred: bool,
    can_sneak: bool,
    flash_permission: bool,
    next_creature_flash: std::cell::OnceCell<bool>,
    land_available: std::cell::OnceCell<bool>,
    hand_cast: CastChoices,
    grants: &'a [PlayGrant],
    by_object: std::cell::OnceCell<FastHashMap<ObjectId, SmallVec<[&'a PlayGrant; 1]>>>,
}

impl<'a> PriorityWindow<'a> {
    // CR 305.2, 712.8b — A spent land play rules out every route for
    // the land face, but the same card may still be cast as a spell.
    #[inline]
    fn face_available(
        &self,
        game: &Game,
        card: &PrintedCharacteristics,
        face: &PrintedCharacteristics,
    ) -> bool {
        let player = self.player;
        let land = face.types.is_land();
        if land {
            if !*self
                .land_available
                .get_or_init(|| game.is_active_player(player) && game.land_play_available(player))
            {
                return false;
            }
        } else if self.locked || !face.types.is_castable() {
            return false;
        }
        // Only rule out faces with no possible instant timing. A front
        // can grant its other face permission, and the exact route still
        // decides conditions, costs and creature-land timing below.
        self.sorcery_timing
            || self.can_sneak
            || self.flash_permission
            || face.is_instant_speed()
            || !face.statics.is_empty()
            || !card.statics.is_empty()
            || !face.additional_costs.is_empty()
            || (!land && !self.rules.flash_spells.is_empty())
            || (face.types.is_creature()
                && *self.next_creature_flash.get_or_init(|| {
                    !game.state.effects.is_empty()
                        && game.has_next_creature_cast_flash(player, false)
                }))
    }

    // Build only if a face needs routes. Keep issuance order within each
    // appearance, including when other cards' grants intervene.
    fn grants_on(&self, object: ObjectId) -> impl Iterator<Item = &'a PlayGrant> + '_ {
        let (single, many) = match self.grants {
            [] => (None, None),
            [grant] => (Some(grant).filter(|g| g.object == object), None),
            grants => {
                let index = self.by_object.get_or_init(|| {
                    let mut index =
                        FastHashMap::with_capacity_and_hasher(grants.len(), Default::default());
                    for grant in grants {
                        index
                            .entry(grant.object)
                            .or_insert_with(SmallVec::new)
                            .push(grant);
                    }
                    index
                });
                (None, index.get(&object))
            }
        };
        single
            .into_iter()
            .chain(many.into_iter().flatten().copied())
    }
}

impl Game {
    /// Whether a ChooseMode index at this decision is an announced X quantity
    /// (X for a spell or activation, a replicate count, a payment's X, or
    /// assigned combat damage). Target division uses its own `division_amount`
    /// field rather than aliasing X.
    pub(crate) fn announces_x(&self) -> bool {
        matches!(
            self.pending_choice,
            Some(
                PendingChoice::AnnounceX { .. }
                    | PendingChoice::ActivationX { .. }
                    | PendingChoice::TurnFaceUpX { .. }
            )
        ) || self.state.suspended_decision.as_ref().is_some_and(|s| {
            matches!(
                s.decision,
                Decision::ChoosePaymentX { .. } | Decision::AssignCombatDamage { .. }
            ) || matches!(&s.decision, Decision::ManaUpfront {activation,..} if activation.needs_x())
        })
    }

    #[cfg(test)]
    pub(crate) fn action_description(&self, action: &Action) -> Option<String> {
        self.action_description_with_trigger(
            &self.view_for_seat(
                self.action_space()
                    .and_then(|space| space.player)
                    .unwrap_or_else(|| action.player()),
            ),
            action,
            self.action_trigger(action),
            &mut TriggerDescriptions::default(),
            None,
        )
    }

    pub(crate) fn action_trigger(&self, action: &Action) -> Option<&PendingTrigger> {
        let Action::ChooseTrigger { trigger_id, .. } = action else {
            return None;
        };
        self.state
            .trigger_placement
            .as_ref()?
            .remaining
            .iter()
            .find(|t| t.id == *trigger_id)
    }

    pub(crate) fn action_description_with_trigger<'a>(
        &'a self,
        visible: &View<'a>,
        action: &Action,
        trigger: Option<&'a PendingTrigger>,
        descriptions: &mut TriggerDescriptions<'a>,
        taps: Option<&super::payment::HelpTapChoices<'_>>,
    ) -> Option<String> {
        if let Some(opening) = self
            .state
            .opening()
            .filter(|_| self.state.suspended_decision.is_none())
        {
            return opening.action_description(self, action);
        }
        let choosing_evidence = || {
            self.state
                .suspended_decision
                .as_ref()
                .and_then(|s| s.decision.mana_evidence_threshold())
                .is_some()
        };
        match action {
            Action::ActivateCardAbility {
                object,
                player,
                ability_index,
            } => {
                let card = self.state.card_of(*object)?;
                let ability = self.card_ability_in_zone(*player, card, *ability_index)?;
                if let Some(amount) = self.scavenge_amount(*object, &ability) {
                    return Some(format!(
                        "Scavenge {} ({}, Exile: Put {} +1/+1 counters on target creature)",
                        self.observed_object_name(*object),
                        cost_description(&self.card_activation_cost(*player, card, &ability)),
                        amount,
                    ));
                }
                let zone = ability.zone;
                if ability.effects.modes().is_none() {
                    self.card_abilities(*object, 0)
                        .filter(|other| other.zone == zone && !other.scavenge)
                        .nth(1)?;
                }
                Some(format!(
                    "Activate {}: {}",
                    self.observed_object_name(*object),
                    activated_ability_description(&crate::cards::tokens::public_activation(
                        &ability
                    )),
                ))
            }
            Action::ChooseTarget { target, .. } => {
                let decision = &self.state.suspended_decision.as_ref()?.decision;
                let label = || match *target {
                    Target::Player(seat) => Some(format!("Seat {}", seat.0 + 1)),
                    Target::Permanent(id) => {
                        Some(self.observed_object_name(self.permanent_object(id)?))
                    }
                    _ => None,
                };
                match decision {
                    Decision::EnterAttacking { object, .. } => Some(format!(
                        "Attack {} with {}",
                        label()?,
                        self.state.entry_object(*object).name,
                    )),
                    Decision::AttachOnEntry { aura, .. } => Some(format!(
                        "Attach {} to {}",
                        self.state.entry_object(*aura).name,
                        label()?,
                    )),
                    Decision::Proliferate { .. } => Some(format!("Proliferate {}", label()?)),
                    _ => None,
                }
            }
            Action::DeclareAttacker {
                permanent,
                attack: Some(super::combat::AttackTarget::Permanent(object)),
                exert,
                ..
            } => Some(format!(
                "Attack {} (object {}) with {}{}",
                self.observed_object_name(*object),
                self.object_event_ref(*object)?.entity.0,
                self.observed_object_name(self.permanent_object(*permanent)?),
                if *exert { " (exert)" } else { "" }
            )),
            Action::DeclareAttacker {
                permanent,
                attack: Some(super::combat::AttackTarget::Player(seat)),
                exert: true,
                ..
            } => Some(format!(
                "Attack Seat {} with {} (exert)",
                seat.0 + 1,
                self.observed_object_name(self.permanent_object(*permanent)?),
            )),
            Action::CastSpell { object, .. } | Action::SelectCard { object, .. }
                if let Some(Decision::CastDuringResolution { offer, .. }) =
                    self.state.suspended_decision.as_ref().map(|s| &s.decision)
                    && matches!(
                        offer.cost,
                        PlayCost::PayCountersManaValue(_) | PlayCost::Discard
                    ) =>
            {
                let card = &self.state[*object];
                let profile = action.spell_profile();
                let cast = offer.cast_choices(card, profile)?;
                let face = cast.spell(card);
                let price = if let PlayCost::PayCountersManaValue(kind) = offer.cost {
                    let counters = crate::agent::ability_description::counters_description(
                        cast.mana_value(card, face).into(),
                        Some(kind),
                    );
                    format!("paying {counters}")
                } else {
                    "discarding a card".into()
                };
                Some(format!(
                    "Cast {}{} by {price}",
                    face.name,
                    spell_profile_label(profile, face)
                ))
            }
            Action::CastSpell {
                object,
                route: None,
                ..
            } if self.state.suspended_decision.is_none()
                && !action.flash_cleanup_sacrifice()
                && let Some(source) = self.preparation_source(*object) =>
            {
                Some(format!(
                    "Cast {} from {} (object {})",
                    self.state[*object].name, self.state[source].name, self.state[source].id.0
                ))
            }
            Action::CastSpell { object, player, .. } | Action::PlayLand { object, player, .. }
                if let Some(route) = self
                    .resolved_play_route(action)
                    .or_else(|| action.flash_cleanup_sacrifice().then_some(PlayRoute::Hand)) =>
            {
                use crate::flow::cast_permission::PlayRoute;
                let card = default_content_pack()
                    .spell_definition(&self.state[*object], action.spell_profile())?;
                let terms = match &route {
                    PlayRoute::Static {
                        source,
                        kind: Some(kind),
                        ..
                    } => format!(
                        "using {} (object {}, {kind:?} for this turn)",
                        self.state[*source].name, self.state[*source].id.0
                    ),
                    PlayRoute::Grant(key) => {
                        let grant = self.grant_by_key(*object, *key)?;
                        let price = if matches!(action, Action::CastSpell { .. })
                            && !matches!(action.spell_profile(), SpellProfile::Swapped(_))
                        {
                            self.priority_cast_price(
                                *player,
                                *object,
                                action.spell_profile(),
                                Some(route),
                                action.flash_cleanup_sacrifice(),
                            )
                            .and_then(|price| {
                                price.mana.map(|cost| match price.spending {
                                    Some(spending) => cost.spent_as(spending),
                                    None => cost,
                                })
                            })
                        } else {
                            None
                        };
                        let route = if grant.is_keyword(PlayKeyword::Foretold) {
                            "using foretell".to_string()
                        } else if grant.is_keyword(PlayKeyword::Plot) {
                            "from exile (plotted)".to_string()
                        } else if grant.until
                            == crate::state::permission::PlayDuration::WhileInExileAfterThisTurn
                        {
                            "from exile after warp".to_string()
                        } else if grant.is_keyword(PlayKeyword::Adventure) {
                            "from exile on an adventure".to_string()
                        } else if grant.is_keyword(PlayKeyword::Flashback) {
                            "with granted flashback".to_string()
                        } else if grant.is_keyword(PlayKeyword::Harmonize) {
                            "with granted harmonize".to_string()
                        } else {
                            let using = grant
                                .origin
                                .and_then(|id| default_content_pack().definition(id))
                                .map(|def| def.name.to_string())
                                .unwrap_or_else(|| format!("permission {}", key + 1));
                            format!("using {using}")
                        };
                        format!(
                            "{route}{}",
                            price
                                .map(|cost| format!(" for {}", cost_description(&cost)))
                                .unwrap_or_default()
                        )
                    }
                    PlayRoute::Hand => "from hand".into(),
                    _ => {
                        let permission = self.resolve_play_permission(*object, route)?;
                        let play = permission.static_play()?;
                        match (route, &play.from, play.keyword) {
                            (_, _, Some(PlayKeyword::Aftermath)) => "with aftermath".into(),
                            (_, _, Some(PlayKeyword::Flashback)) => "with printed flashback".into(),
                            (_, _, Some(PlayKeyword::Warp)) => {
                                let PlayCost::Mana(cost) = &play.terms.cost else {
                                    return None;
                                };
                                let price = std::iter::once(cost_description(cost))
                                    .chain(
                                        play.terms.additional_costs.iter().map(payment_description),
                                    )
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                format!("with warp for {price}")
                            }
                            (_, _, Some(PlayKeyword::Escape)) => "with escape".into(),
                            (_, _, Some(PlayKeyword::Blitz)) => "with blitz".into(),
                            (_, _, Some(PlayKeyword::Harmonize)) => match &play.terms.cost {
                                PlayCost::Mana(cost) => {
                                    format!("with harmonize for {}", cost_description(cost))
                                }
                                _ => "with harmonize".into(),
                            },
                            (_, _, Some(PlayKeyword::Mayhem)) => match &play.terms.cost {
                                PlayCost::Mana(cost) => {
                                    format!("with mayhem for {}", cost_description(cost))
                                }
                                _ => "with mayhem".into(),
                            },
                            (_, _, Some(PlayKeyword::Sneak)) => match &play.terms.cost {
                                PlayCost::Sneak(Some(cost)) => {
                                    format!("with sneak for {}", cost_description(cost))
                                }
                                _ => "with printed sneak".into(),
                            },
                            (_, _, Some(PlayKeyword::BeamMeUp)) => match &play.terms.cost {
                                PlayCost::BeamMeUp(cost) => {
                                    format!("with beam me up for {}", cost_description(cost))
                                }
                                _ => "with beam me up".into(),
                            },
                            (_, _, Some(PlayKeyword::Disturb)) => match &play.terms.cost {
                                PlayCost::Mana(cost) => {
                                    format!("with disturb for {}", cost_description(cost))
                                }
                                _ => "with disturb".into(),
                            },
                            (_, PlayScope::LibraryTop { .. }, _) => "from library".into(),
                            (
                                PlayRoute::Static { source, .. },
                                PlayScope::ExiledWithSource { .. } | PlayScope::ExiledWithChosen,
                                _,
                            ) => {
                                format!(
                                    "from among the cards exiled with {}",
                                    self.state[source].name
                                )
                            }
                            (
                                _,
                                PlayScope::Zone {
                                    zone: ZoneType::Hand,
                                    ..
                                },
                                _,
                            ) if play.terms.cost == PlayCost::WithoutPayingManaCost => {
                                "from hand without paying its mana cost".into()
                            }
                            (PlayRoute::Static { source, .. }, PlayScope::AnyOf(_), _)
                                if play.terms.cost == PlayCost::WithoutPayingManaCost =>
                            {
                                let zone = self
                                    .state
                                    .zones
                                    .zone_of(*object)
                                    .map_or("outside the game", zone_word);
                                format!(
                                    "from {zone} without paying its mana cost ({}, object {})",
                                    self.state[source].name, self.state[source].id.0
                                )
                            }
                            (
                                _,
                                PlayScope::Zone {
                                    zone: ZoneType::Graveyard,
                                    ..
                                },
                                _,
                            ) if play.terms.leave_stack == LeaveStack::Exile => {
                                "with granted flashback".into()
                            }
                            (
                                _,
                                PlayScope::ThisCard(ZoneType::Graveyard)
                                | PlayScope::Zone {
                                    zone: ZoneType::Graveyard,
                                    ..
                                },
                                _,
                            ) => match play.terms.additional_costs.as_slice() {
                                [crate::state::ability::PaymentCost::Forage] => {
                                    "from graveyard by foraging".into()
                                }
                                [crate::state::ability::PaymentCost::RemoveCounters {
                                    count,
                                    ..
                                }] => format!("from graveyard by removing {count} counters"),
                                _ => "from graveyard".into(),
                            },
                            (_, PlayScope::ExiledWithCounter { counter, .. }, _) => {
                                format!(
                                    "from exile with a {} counter",
                                    counter.name().replace('_', " ")
                                )
                            }
                            _ => match self.state.zones.zone_of(*object) {
                                Some(zone) => {
                                    format!("from {}", zone_word(zone))
                                }
                                None => "from outside the game".into(),
                            },
                        }
                    }
                };
                let verb = if card.types.is_land() { "Play" } else { "Cast" };
                let timing = if action.flash_cleanup_sacrifice() {
                    " with its own flash (sacrifice at cleanup)"
                } else {
                    ""
                };
                Some(format!(
                    "{verb} {}{} {terms}{timing}",
                    card.name,
                    spell_profile_label(action.spell_profile(), card)
                ))
            }
            Action::CastSpell {
                object,
                route: None,
                profile: SpellProfile::FaceDown,
                ..
            } => Some(face_down_label(self.state[*object].retained_base().1)),
            Action::CastSpell {
                object,
                route: None,
                ..
            }
            | Action::PlayLand {
                object,
                route: None,
                ..
            } if !action.spell_profile().is_front() => {
                let face = default_content_pack()
                    .spell_definition(&self.state[*object], action.spell_profile())?;
                let verb = if face.types.is_land() { "Play" } else { "Cast" };
                Some(format!(
                    "{verb} {}{}",
                    face.name,
                    spell_profile_label(action.spell_profile(), face)
                ))
            }
            Action::ActivateAbility {
                player,
                permanent,
                ability_index,
            } => {
                let view = self.characteristics(*permanent);
                let ability = view.activated_abilities.get(*ability_index)?;
                if let Some(cost) = ability.loyalty_cost() {
                    let adjustment = self.loyalty_cost_adjustment(
                        *player,
                        ActivationSource::Permanent(*permanent),
                        ability,
                    );
                    let cost = match cost {
                        _ if adjustment == 0 => cost.to_string(),
                        crate::state::card::LoyaltyCost::Fixed(value) => {
                            let delta = i32::from(value) + adjustment;
                            if delta == 0 {
                                "[0]".to_string()
                            } else {
                                format!("[{delta:+}]")
                            }
                        }
                        crate::state::card::LoyaltyCost::MinusX => format!("[−X {adjustment:+}]"),
                    };
                    return Some(format!(
                        "{} {cost}: {}",
                        view.name,
                        program_description(&ability.effects)
                    ));
                }
                if ability.is_simple_mana_tap() {
                    let name = self.observed_object_name(self.permanent_object(*permanent)?);
                    let factor = self.tap_multiplier(*player, *permanent);
                    let mut choices = ability.mana_choices()?;
                    scale_mana_choices(&mut choices, factor);
                    return Some(format!(
                        "Tap {name} for {}",
                        mana_choices_description(&choices)
                    ));
                }
                if !ability.has_grantor_cost() {
                    if ability.effects.modes().is_none() {
                        view.activated_abilities
                            .iter()
                            .filter(|other| {
                                other.loyalty_cost().is_none()
                                    && !other.is_simple_mana_tap()
                                    && !other.has_grantor_cost()
                            })
                            .nth(1)?;
                    }
                    let name = self.observed_object_name(self.permanent_object(*permanent)?);
                    return Some(format!(
                        "Activate {name}: {}",
                        activated_ability_description(&crate::cards::tokens::public_activation(
                            &ability.ability
                        ))
                    ));
                }
                let grantor = self
                    .state
                    .permanent_of(ability.acquired?.attachment?.grantor)?;
                // Two grantors of one ability differ only by the grantor named.
                let also_tap = if ability.taps_source() { ", {T}," } else { "" };
                let grantor_cost =
                    paid_object_verb(ability.grantor_costs().next()?).to_ascii_lowercase();
                Some(format!(
                    "Activate ability of {}: pay {}{also_tap} and {grantor_cost} {} (permanent {}) — {}",
                    view.name,
                    cost_description(&ability.mana_cost),
                    self.characteristics(grantor).name,
                    self.state.permanents[grantor].as_ref()?.id.0,
                    program_description(&ability.effects)
                ))
            }
            Action::ChooseTrigger { .. } => {
                let trigger = trigger?;
                let text = descriptions.pending(visible, trigger)?;
                const PREFIX: &str = "Put on stack next — ";
                let mut label = String::with_capacity(PREFIX.len() + text.len());
                label.push_str(PREFIX);
                label.push_str(&text);
                if let Some(event) = trigger
                    .context
                    .and_then(|context| self.trigger_event_label(context, visible))
                {
                    label.push_str(&event);
                }
                Some(label)
            }
            Action::WaterbendTap { player, permanent } => {
                // A tap says what it pays unless it only waterbends, which
                // keeps its type name.
                let (_, payment, _) = self
                    .paying()
                    .filter(|_| self.state.suspended_decision.is_none())?;
                let single;
                let options = if let Some(taps) = taps {
                    taps.get(*permanent)?
                } else {
                    single = self.help_tap_options(*player, payment, *permanent);
                    &single
                };
                if options.iter().all(|paid| paid.toward == Toward::Waterbend) {
                    return None;
                }
                let name = self.observed_object_name(self.permanent_object(*permanent)?);
                Some(format!("Tap {name} to pay {}", tap_payments_text(options)))
            }
            // A fixed source tapped while an announced or resolution mana cost is paid.
            Action::TapForMana { player, permanent }
                if (self.state.suspended_decision.is_none()
                    && matches!(self.paying(), Some((_, _, CostComponent::Mana { .. }))))
                    || matches!(
                        self.state.suspended_decision.as_ref().map(|s| &s.decision),
                        Some(Decision::Payment(payment))
                            if matches!(payment.owed.first(), Some(CostComponent::Mana { .. }))
                    ) =>
            {
                let name = self.observed_object_name(self.permanent_object(*permanent)?);
                let mut output = self.fixed_tap(*permanent)?.mana;
                output.scale(self.tap_multiplier(*player, *permanent));
                Some(format!("Tap {name} for {}", mana_description(&output)))
            }
            Action::PayLifeToAddMana { .. } => Some("Pay 1 life: Add {C}".into()),
            Action::TurnFaceUp { object, .. }
                if self.state.zones.zone_of(*object) == Some(ZoneType::Command) =>
            {
                Some(format!("Turn {} face up", self.agenda_label(*object)?))
            }
            Action::TurnFaceUp { object, .. } => Some(format!(
                "Turn {} face up for {}",
                self.state[*object].retained_base().1.name,
                self.turn_up_mana_costs(*object)
                    .map(|cost| cost_description(&cost))
                    .collect::<Vec<_>>()
                    .join(" or ")
            )),
            Action::UnlockDoor { object, door, .. } => {
                let (left, right) = self.state[*object].copiable_face().split_halves()?;
                let half = if *door == RoomDoor::Left { left } else { right };
                // An unlock instruction opens the door without paying its cost.
                if matches!(
                    self.state.suspended_decision.as_ref().map(|s| &s.decision),
                    Some(Decision::ChooseRoomDoor { .. })
                ) {
                    return Some(format!("Unlock {}", half.name));
                }
                let cost = self.locked_door_cost(*object, *door)?;
                Some(format!(
                    "Unlock {} for {}",
                    half.name,
                    cost_description(&cost)
                ))
            }
            Action::LockDoor { object, door, .. } => {
                let (left, right) = self.state[*object].copiable_face().split_halves()?;
                let half = if *door == RoomDoor::Left { left } else { right };
                Some(format!("Lock {}", half.name))
            }
            Action::TakeCompanion { object, .. } => Some(format!(
                "Put {} into your hand for {{3}}",
                self.state[*object].name
            )),
            Action::Plot {
                player,
                object,
                granted,
            } => {
                let cost = self.plot_cost(*player, *object, *granted)?;
                let from = if self
                    .state
                    .zones
                    .contains(*object, ZoneType::Library, *player)
                {
                    " from library"
                } else {
                    ""
                };
                Some(format!(
                    "Plot {}{from} {}",
                    self.state[*object].name,
                    cost_description(&cost)
                ))
            }
            Action::Foretell {
                object: object_id, ..
            } => Some(format!("Foretell {}", self.state[*object_id].name)),
            Action::Suspend {
                object: object_id, ..
            } => Some(format!("Suspend {}", self.state[*object_id].name)),
            Action::ChooseMode { mode, .. } => self.mode_description(*mode),
            // CR 702.94a. Neither offer names the card: a declined reveal
            // leaves no label an opponent could read it from.
            Action::PayCost { .. } if choosing_evidence() => Some("Finish exiling cards".into()),
            Action::PayCost { .. } if self.pending_miracle_cost().is_some() => {
                Some("Reveal for miracle".into())
            }
            Action::Decline { .. } if self.pending_miracle_cost().is_some() => {
                Some("Don't reveal".into())
            }
            Action::PayCost { .. } => match &self.pending_choice {
                Some(PendingChoice::FreeCastChoice { .. }) => {
                    Some("Cast without paying its mana cost".into())
                }
                Some(PendingChoice::CastCostChoice {
                    player,
                    object,
                    cast,
                    step,
                }) => match self
                    .cast_cost_prompt(*player, *object, cast, *step)
                    .as_ref()?
                {
                    CastCostPrompt::Alternative(_, cost) => Some(match cost {
                        cost @ AlternativeCost::Pay { .. } if cost.exile_from_hand_mana_value_x().is_some() => {
                            "Exile a card from your hand instead of paying the mana cost; X is its mana value".to_string()
                        }
                        cost @ AlternativeCost::Pay { .. } if cost.exile_from_hand().is_some() => {
                            let cards = match cost.exile_from_hand_count() {
                                2 => "two cards".to_string(),
                                1 => "a card".to_string(),
                                n => format!("{n} cards"),
                            };
                            match cost.life() {
                                0 => format!("Exile {cards} from your hand instead of paying the mana cost"),
                                life => format!("Pay {life} life and exile {cards} from your hand instead of paying the mana cost"),
                            }
                        }
                        AlternativeCost::Surge(cost) => {
                            format!("Surge {}", cost_description(cost))
                        }
                        route @ AlternativeCost::Pay {
                            cost, cast_with, ..
                        } => match cost.as_ref() {
                            crate::state::ability::PaymentCost::OpponentGainsLife(life) => format!(
                                "Have an opponent gain {life} life instead of paying the mana cost"
                            ),
                            _ if *cast_with == Some(PlayKeyword::AlternativeCost) => format!(
                                "Pay the printed alternative cost {}",
                                cost_description(&route.mana())
                            ),
                            _ => format!(
                                "Pay {} instead of the mana cost",
                                cost_description(&route.mana())
                            ),
                        },
                        AlternativeCost::WebSlinging(cost) => format!(
                            "Web-slinging: pay {} and return a tapped creature to hand",
                            cost_description(cost)
                        ),
                        AlternativeCost::Evoke(cost) => {
                            format!("Evoke {}", payment_description(cost))
                        }
                        AlternativeCost::Blitz(cost) => {
                            format!("Blitz {}", payment_description(cost))
                        }
                        AlternativeCost::Dash(cost) => {
                            format!("Dash {}", cost_description(cost))
                        }
                        AlternativeCost::Sneak(cost) => format!(
                            "Sneak {}: return an unblocked attacker you control",
                            cost_description(cost)
                        ),
                        AlternativeCost::Emerge { cost, from } => format!(
                            "Emerge {}: sacrifice {}",
                            cost_description(cost),
                            with_indefinite_article(&predicate_description(from, "permanent"))
                        ),
                        AlternativeCost::Impending(cost) => {
                            format!("Impending {}", cost_description(cost))
                        }
                        AlternativeCost::Cleave(_)
                        | AlternativeCost::Overload(_)
                        | AlternativeCost::Bestow(_) => return None,
                    }),
                    CastCostPrompt::Casualty(_, instance) => Some(format!(
                        "Casualty {}: sacrifice a creature with power {} or greater (from {} #{})",
                        instance.power,
                        instance.power,
                        self.observed_object_name(instance.grant.source),
                        self.observed_object_id(instance.grant.source).0
                    )),
                    CastCostPrompt::Conspire(_, grant) => Some(format!(
                        "Conspire with {} #{}",
                        self.observed_object_name(grant.source),
                        self.observed_object_id(grant.source).0
                    )),
                    CastCostPrompt::Additional(_, _, cost) => match cost {
                        AdditionalCost::Bargain => {
                            Some("Bargain: sacrifice an artifact, enchantment or token".into())
                        }
                        AdditionalCost::CollectEvidence(value) => {
                            Some(format!("Collect evidence {value}"))
                        }
                        AdditionalCost::Gift(gift) => {
                            Some(format!("Promise an opponent a gift: {}", gift.name()))
                        }
                        AdditionalCost::FlashSurcharge(cost) => Some(capitalized(format!(
                            "{} to cast as though it had flash",
                            flash_surcharge_description(cost)
                        ))),
                        AdditionalCost::Optional(
                            crate::state::ability::PaymentCost::TapPower {
                                power,
                                toward: Toward::Teamwork,
                            },
                        ) => Some(format!(
                            "Teamwork {power}: tap creatures with total power {power} or more"
                        )),
                        AdditionalCost::Optional(
                            crate::state::ability::PaymentCost::BeholdChosenType { count, .. },
                        ) => Some(format!("Behold {count} creatures of a type you choose")),
                        AdditionalCost::Kicker(_)
                        | AdditionalCost::Entwine(_)
                        | AdditionalCost::Optional(_)
                        | AdditionalCost::Pay(_)
                        | AdditionalCost::Multikicker(_)
                        | AdditionalCost::Squad(_)
                        | AdditionalCost::AnyNumber(_)
                        | AdditionalCost::Replicate(_) => None,
                        AdditionalCost::Buyback(cost) => {
                            Some(format!("Buyback {}", payment_description(cost)))
                        }
                        AdditionalCost::Offspring(cost) => {
                            Some(format!("Offspring {}", payment_description(cost)))
                        }
                        AdditionalCost::Casualty { cost, .. } => {
                            Some(format!("Casualty: {}", payment_description(cost)))
                        }
                    },
                },
                Some(PendingChoice::Pay { payment, .. }) => match &payment.owed[0] {
                    CostComponent::TapPower { toward, .. } => Some(
                        match toward {
                            Toward::Saddle => "Finish saddling",
                            Toward::Teamwork => "Finish teamwork",
                            _ => "Finish crewing",
                        }
                        .into(),
                    ),
                    CostComponent::ExileFromGraveyardSymbols { .. }
                    | CostComponent::CollectEvidence { .. }
                    | CostComponent::ExileFromGraveyardCardTypes { .. }
                    | CostComponent::Craft { .. } => Some("Finish exiling cards".into()),
                    CostComponent::ExileTotalManaValue { .. } => {
                        Some("Finish exiling permanents".into())
                    }
                    _ => None,
                },
                None => match &self.state.suspended_decision.as_ref()?.decision {
                    Decision::Payment(progress)
                        if matches!(
                            progress.owed.first(),
                            Some(CostComponent::CollectEvidence { .. })
                        ) =>
                    {
                        Some("Finish exiling cards".into())
                    }
                    _ => None,
                },
                _ => None,
            },
            Action::SelectCard {
                object: object_id, ..
            } => {
                let name = &self.state.entry_object(*object_id).name;
                if choosing_evidence() {
                    return Some(format!("Exile {name} to pay"));
                }
                if matches!(self.pending_choice, Some(PendingChoice::Splice { .. })) {
                    return Some(format!("Splice {name}"));
                }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::HarmonizeTap { .. })
                ) {
                    let reduction = self.harmonize_reduction(*object_id);
                    return Some(format!(
                        "Tap {name} for harmonize (reduce by {{{reduction}}})"
                    ));
                }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::EmergeSacrifice { .. })
                ) {
                    let reduction = self.object_mana_value(*object_id);
                    return Some(format!(
                        "Sacrifice {name} to emerge (reduce by {{{reduction}}})"
                    ));
                }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::ActivationUnattach { .. })
                ) {
                    return Some(format!("Unattach {name}"));
                }
                let leaving = |verb: &str, suffix: &str| {
                    let lost = self
                        .pending_spell_cast()
                        .and_then(|(spell, _)| self.spell_on_stack(spell))
                        .and_then(|spell| {
                            let costs = &spell.announced_costs;
                            match (
                                costs.casualty_grants().any(|g| g.source == *object_id),
                                costs.conspire_grants().any(|g| g.source == *object_id),
                            ) {
                                (true, true) => Some("casualty and conspire"),
                                (true, false) => Some("casualty"),
                                (false, true) => Some("conspire"),
                                _ => None,
                            }
                        });
                    if let Some(lost) = lost {
                        format!(
                            "{verb} {name} #{}{suffix} (loses paid {lost})",
                            self.observed_object_id(*object_id).0
                        )
                    } else {
                        format!("{verb} {name}{suffix}")
                    }
                };
                let forage = || {
                    if self.state.permanent_of(*object_id).is_some() {
                        leaving("Sacrifice", " (forage)")
                    } else {
                        format!("Exile {name} (forage)")
                    }
                };
                if self
                    .state
                    .suspended_decision
                    .as_ref()
                    .and_then(|s| s.decision.mana_forage_exiled())
                    .is_some()
                {
                    return Some(forage());
                }
                let paying =
                    self.paying()
                        .and_then(|(payer, payment, component)| match component {
                            CostComponent::ExileFromHand { .. }
                            | CostComponent::Exile { .. }
                            | CostComponent::ExileTotalManaValue { .. } => {
                                Some(format!("Exile {name} to pay"))
                            }
                            CostComponent::Reveal(_) => Some(format!("Reveal {name} to pay")),
                            CostComponent::Behold { exile, .. } => {
                                Some(self.behold_label(*object_id, *exile))
                            }
                            CostComponent::Blight(_) => Some(format!("Blight {name}")),
                            CostComponent::Choose(_) => Some(format!("Choose {name}")),
                            CostComponent::Unattach(_) => Some(format!("Unattach {name}")),
                            CostComponent::AnyOf(_) | CostComponent::BeholdChosenType { .. } => {
                                None
                            }
                            CostComponent::TapPower {
                                toward: Toward::Saddle,
                                ..
                            } => Some(format!("Tap {name} to saddle")),
                            CostComponent::TapPower {
                                toward: Toward::Teamwork,
                                ..
                            } => Some(format!("Tap {name} for teamwork")),
                            CostComponent::TapPower { .. } => Some(format!("Tap {name} to crew")),
                            CostComponent::Tap(_, Toward::Station) => {
                                Some(format!("Tap {name} to station"))
                            }
                            CostComponent::Tap(..) => Some(format!("Tap {name} to pay")),
                            CostComponent::Sacrifice(_, Toward::Bargain) => {
                                Some(leaving("Sacrifice", " (bargain)"))
                            }
                            CostComponent::Sacrifice(_, Toward::Casualty) => {
                                Some(leaving("Sacrifice", " (casualty)"))
                            }
                            CostComponent::Sacrifice(..) | CostComponent::SacrificePower { .. } => {
                                Some(leaving("Sacrifice", ""))
                            }
                            CostComponent::ReturnToHand(..) => Some(leaving("Return", " to hand")),
                            CostComponent::ExileFromGraveyard { .. }
                            | CostComponent::ExileFromGraveyardSymbols { .. }
                            | CostComponent::CollectEvidence { .. }
                            | CostComponent::Craft { .. }
                            | CostComponent::ExileFromGraveyardCardTypes { .. } => {
                                Some(format!("Exile {name} to pay"))
                            }
                            CostComponent::Forage { .. } => Some(forage()),
                            CostComponent::Mana { .. }
                                if self.payment_help(payer, payment).delve.is_some()
                                    && self.state.suspended_decision.is_none() =>
                            {
                                Some(format!("Exile {name} to pay {{1}} (delve)"))
                            }
                            CostComponent::RemoveCounters { kind: None, .. } => {
                                Some(format!("Remove a counter from {name}"))
                            }
                            CostComponent::RemoveCounters {
                                kind: Some(kind), ..
                            } => Some(format!(
                                "Remove a {} counter from {name}",
                                counter_description(*kind)
                            )),
                            CostComponent::Discard
                            | CostComponent::DiscardMatching(_)
                            | CostComponent::Mana { .. }
                            | CostComponent::TapPays { .. }
                            | CostComponent::Life(_)
                            | CostComponent::LifeForMana(_)
                            | CostComponent::OpponentGainsLife(_)
                            | CostComponent::RemoveSourceCounters(..)
                            | CostComponent::AddCounters(..)
                            | CostComponent::RemovePlayerCounters(..)
                            | CostComponent::GetCounters(..)
                            | CostComponent::DiscardAtRandom
                            | CostComponent::RevealChosen
                            | CostComponent::DiscardHand
                            | CostComponent::Loyalty(_)
                            | CostComponent::Source(_)
                            | CostComponent::Grantor(..) => None,
                        });
                if let Some(label) = paying {
                    Some(label)
                } else if let Some(Decision::Payment(progress) | Decision::Behold(progress)) =
                    self.state.suspended_decision.as_ref().map(|s| &s.decision)
                {
                    match progress.current() {
                        Some(CostComponent::Sacrifice(..)) => Some(format!("Sacrifice {name}")),
                        Some(CostComponent::ReturnToHand(..)) => {
                            Some(format!("Return {name} to hand"))
                        }
                        Some(CostComponent::RemoveCounters { kind: None, .. }) => {
                            Some(format!("Choose a counter on {name}"))
                        }
                        Some(CostComponent::RemoveCounters {
                            kind: Some(kind), ..
                        }) => Some(format!(
                            "Remove a {} counter from {name}",
                            counter_description(*kind)
                        )),
                        Some(
                            CostComponent::Exile { .. }
                            | CostComponent::ExileFromGraveyard { .. }
                            | CostComponent::ExileFromGraveyardSymbols { .. }
                            | CostComponent::CollectEvidence { .. }
                            | CostComponent::Craft { .. }
                            | CostComponent::ExileFromGraveyardCardTypes { .. },
                        ) => Some(format!("Exile {name} to pay")),
                        Some(CostComponent::Behold { exile, .. }) => {
                            Some(self.behold_label(*object_id, *exile))
                        }
                        Some(CostComponent::Blight(_)) => Some(format!("Blight {name}")),
                        Some(CostComponent::Choose(_)) => Some(format!("Choose {name}")),
                        _ => None,
                    }
                } else if let Some(suspended) = &self.state.suspended_decision {
                    match &suspended.decision {
                        Decision::ManaUpfront { tap_remaining, .. } if *tap_remaining > 0 => {
                            Some(format!("Tap {} to pay", self.state[*object_id].name))
                        }
                        Decision::ManaUpfront {
                            departure_remaining,
                            activation,
                            ..
                        } if *departure_remaining > 0 => Some(if activation.exile.is_some() {
                            format!("Exile {name} to pay")
                        } else {
                            format!("Sacrifice {name}")
                        }),
                        Decision::ChooseObject { effect, .. } => Some(format!(
                            "{} {}",
                            choice_verb(effect),
                            self.state[*object_id].name
                        )),

                        Decision::CastDuringResolution { offer, .. } => {
                            Some(match (&offer.cost, offer.keyword) {
                                (PlayCost::Mana(cost), Some(PlayKeyword::Madness)) => {
                                    format!(
                                        "Cast {name} with madness for {}",
                                        cost_description(cost)
                                    )
                                }
                                (PlayCost::WithoutPayingManaCost, _) => {
                                    format!("Cast {name} without paying its mana cost")
                                }
                                _ => format!("Cast {name}"),
                            })
                        }
                        Decision::Vote { .. } => Some(format!("Vote for {name}")),
                        Decision::SelectObjects { .. } => Some(format!("Select {name}")),
                        Decision::OpponentSplitsRevealed { .. } => Some(format!("Choose {name}")),
                        Decision::OrderLibrary { end, .. } => Some(format!(
                            "Put {} next on the {}",
                            self.state[*object_id].name,
                            match OrderedEnd::from(*end) {
                                OrderedEnd::Top => "top",
                                OrderedEnd::Bottom => "bottom",
                            }
                        )),
                        Decision::OrderGraveyard { .. } => {
                            Some(format!("Put {name} next in your graveyard (top first)"))
                        }
                        Decision::OrderSpellCopies { .. } => {
                            let recipient = self.observed_object_name(*object_id);
                            Some(format!("Resolve the copy targeting {recipient} next"))
                        }
                        Decision::ManifestDread { .. } => {
                            Some(format!("Manifest {}", self.state[*object_id].name))
                        }
                        Decision::Surveil { .. } => Some(format!(
                            "Put {} into your graveyard",
                            self.state[*object_id].name
                        )),
                        Decision::SearchNamed { .. } => Some(format!(
                            "Exile {} from {}",
                            self.state[*object_id].name,
                            self.state
                                .zones
                                .zone_of(*object_id)
                                .map_or("an unknown zone", zone_phrase)
                        )),
                        Decision::DistributeCounters { kind, .. } => Some(format!(
                            "Assign a {} counter to {}",
                            counter_description(*kind),
                            self.state[*object_id].name
                        )),
                        _ => None,
                    }
                } else {
                    None
                }
            }
            Action::Decline { .. }
                if matches!(self.pending_choice, Some(PendingChoice::Splice { .. })) =>
            {
                Some("Finish splicing".into())
            }
            Action::Decline { .. }
                if matches!(self.pending_choice, Some(PendingChoice::SpellMode { .. }))
                    || self
                        .placing_trigger()
                        .is_some_and(|trigger| self.pending_mode_rule(trigger).is_some()) =>
            {
                Some("Finish choosing modes".into())
            }
            Action::Decline { .. }
                if matches!(
                    &self.pending_choice,
                    Some(PendingChoice::HarmonizeTap { .. })
                ) =>
            {
                Some("Don't tap a creature for harmonize".into())
            }
            Action::Decline { .. }
                if matches!(
                    &self.pending_choice,
                    Some(PendingChoice::FreeCastChoice { .. })
                ) =>
            {
                Some("Pay the mana cost".into())
            }
            Action::Decline { .. }
                if matches!(
                    &self.pending_choice,
                    Some(PendingChoice::CastCostChoice { player, object, cast, step })
                        if matches!(self.cast_cost_prompt(*player, *object, cast, *step),
                            Some(CastCostPrompt::Alternative(_, cost)) if cost.exile_from_hand().is_some() || cost.exile_from_hand_mana_value_x().is_some())
                ) =>
            {
                Some("Pay the mana cost".into())
            }
            Action::Decline { .. } => match &self.state.suspended_decision.as_ref()?.decision {
                Decision::SearchNamed { .. } => Some("Stop searching and shuffle".into()),
                Decision::Surveil { .. } => Some("Keep on top".into()),
                Decision::Proliferate { .. } => Some("Finish proliferating".into()),
                Decision::OrderReplacement { .. } => Some("Don't replace".into()),
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::Library,
                    selected,
                    ..
                } => Some(
                    if selected.is_empty() {
                        "Find nothing"
                    } else {
                        "Finish searching"
                    }
                    .into(),
                ),
                // Ending an entry's selection keeps what was picked.
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::AsEnters(how),
                    selected,
                    ..
                } => Some(
                    match (how, selected.is_empty()) {
                        (crate::state::payment::How::Sacrificed, true) => "Sacrifice nothing",
                        (crate::state::payment::How::Sacrificed, false) => "Finish sacrificing",
                        (_, true) => "Exile nothing",
                        (_, false) => "Finish exiling cards",
                    }
                    .into(),
                ),
                _ => None,
            },
            _ => None,
        }
    }

    /// " — event: Gray Ogre (object 7)": what a trigger's event is about,
    /// as `viewer` sees it, for its placement offer and its stack entry.
    pub(crate) fn trigger_event_label(&self, context: Target, view: &View<'_>) -> Option<String> {
        let visible = view.target(context);
        // Event descriptions use the recorded object appearance, including
        // the card that produced an ability on the stack.
        let source = match context {
            Target::StackSpell(object)
                if self.state.zones.zone_of(object) == Some(ZoneType::Stack) =>
            {
                Some(object)
            }
            _ => visible.stack.and_then(|entry| entry.source_object()),
        };
        let reference = source.map_or(visible.reference, |object| view.object_reference(object));
        if let Some(seat) = reference.player {
            return Some(format!(" — event: Seat {}", seat + 1));
        }
        let definition = default_content_pack()
            .definition(crate::state::card::CardDefId(reference.definition?))?;
        let mut label = format!(" — event: {}", definition.name);
        if let Some(object) = reference.object {
            label.push_str(&format!(" (object {object})"));
        }
        Some(label)
    }

    /// Describe instructions of the resolving spell or ability, whose active
    /// targeting clause is still declared by its stack object.
    fn resolving_effects_description(&self, effects: &[Effect]) -> String {
        let spec = self
            .state
            .suspended_decision
            .as_ref()
            .and_then(|suspended| {
                let frame = &suspended.execution;
                let resolving = self.state.stack_objects.iter().rev().find(|stacked| {
                    match (frame.current().resolution_root(), stacked) {
                        (Some(crate::flow::decision::RootCompletion::Ability(id)), _) => {
                            stacked.id() == *id
                        }
                        (
                            Some(crate::flow::decision::RootCompletion::Spell { object, .. }),
                            crate::state::stack_object::StackObject::Spell(spell),
                        ) => spell.object == *object,
                        _ => false,
                    }
                })?;
                resolving
                    .bound()
                    .clauses()
                    .into_iter()
                    .find(|r| r.id == frame.targets.active)
                    .map(|requirement| requirement.spec.clone())
            });
        effects_description_for(spec.as_ref(), effects)
    }

    fn mode_description(&self, mode: usize) -> Option<String> {
        if let Some(PendingChoice::AnnounceAdditionalCount {
            object, cast, slot, ..
        }) = &self.pending_choice
        {
            let cost = &cast.spell(&self.state[*object]).additional_costs[*slot];
            return Some(match (cost, mode) {
                (AdditionalCost::AnyNumber(PaymentCost::ExileFromHand(predicate)), _) => {
                    let noun = if mode == 1 { "card" } else { "cards" };
                    format!("Exile {mode} {}", predicate_description(predicate, noun))
                }
                (AdditionalCost::AnyNumber(PaymentCost::Sacrifice(cost)), _) => {
                    let noun = if mode == 1 { "permanent" } else { "permanents" };
                    format!(
                        "Sacrifice {mode} {}",
                        predicate_description(&cost.predicate, noun)
                    )
                }
                (AdditionalCost::Multikicker(_), 0) => "Don't kick".into(),
                (AdditionalCost::Multikicker(cost), 1) => {
                    format!("Kick once ({})", payment_description(cost))
                }
                (AdditionalCost::Multikicker(cost), _) => {
                    format!("Kick {mode} times ({} each)", payment_description(cost))
                }
                (AdditionalCost::Squad(_), 0) => "Don't pay squad".into(),
                (AdditionalCost::Squad(cost), _) => {
                    format!("Squad {mode} ({} each)", payment_description(cost))
                }
                _ => return None,
            });
        }
        let mana_label = |mana: &crate::state::mana::Mana| {
            let unit = mana_description(mana);
            Some(match self.state.suspended_decision.as_ref()?.mana_split() {
                Some(split) => format!("Choose {unit} ({})", split.progress()),
                None => format!("Add {unit}"),
            })
        };
        if let Some(suspended) = self.state.suspended_decision.as_ref() {
            if let Decision::ChoosePaymentX {
                kind: PaymentXKind::Repeat(unit),
                ..
            } = &suspended.decision
            {
                let cost = super::decision::payment_x_cost(Some(unit), mode)?;
                let suffix = if mode == 1 { "" } else { "s" };
                return Some(format!(
                    "Pay {} ({mode} time{suffix})",
                    cost_description(&cost)
                ));
            }
            if let Decision::Payment(payment) | Decision::Behold(payment) = &suspended.decision {
                if let Some(CostComponent::RemoveCounters {
                    choosing_from: Some(object),
                    ..
                }) = payment.current()
                {
                    let kind = self
                        .resolution_counter_choices(payment, &suspended.execution, *object)
                        .into_iter()
                        .find(|kind| *kind as usize == mode)?;
                    return Some(format!(
                        "Remove a {} counter from {}",
                        counter_description(kind),
                        self.observed_object_name(*object)
                    ));
                }
            }
        }
        let current = match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::ManaUpfront { activation, .. }) if !activation.needs_x() => {
                Some(&activation.mana_cost)
            }
            Some(Decision::Payment(payment)) => match payment.current() {
                Some(CostComponent::Mana { cost, .. }) => Some(cost),
                _ => None,
            },
            None => match self.paying() {
                Some((_, _, CostComponent::Mana { cost, .. })) => Some(cost),
                _ => None,
            },
            _ => None,
        };
        if let Some(cost) = current {
            return LifePayment::for_mode(cost, mode)
                .map(|payment| format!("Pay 2 life for {}", payment.pip.symbol()));
        }
        match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::AssignCombatDamage {
                attacker,
                blocker,
                remaining,
                last,
                ..
            }) => {
                let Some(blocker) = blocker else {
                    let name = self.observed_object_name(*attacker);
                    return Some(if mode == 0 {
                        format!("{name} assigns combat damage among its blockers")
                    } else {
                        format!("{name} assigns combat damage as though it weren't blocked")
                    });
                };
                let rest = remaining - mode as i32;
                let recipient = if *last {
                    let id = self.state.permanent_of(*attacker)?;
                    match self.state.combat.as_ref()?.defender(id)? {
                        super::combat::AttackTarget::Permanent(object) => {
                            format!("to {}", self.observed_object_name(object))
                        }
                        super::combat::AttackTarget::Player(_) => "to defending player".into(),
                    }
                } else {
                    "left to assign".into()
                };
                Some(format!(
                    "{} assigns {mode} to {}, {rest} {recipient}",
                    self.observed_object_name(*attacker),
                    self.observed_object_name(*blocker)
                ))
            }
            _ if let Some(PendingChoice::DivideAmount {
                slots,
                next,
                remaining,
                parent,
                ..
            }) = &self.pending_choice =>
            {
                let target_name = match parent.chosen().get(slots[*next]) {
                    Some(Target::Player(seat)) => format!("Seat {}", seat.0 + 1),
                    Some(Target::Permanent(id)) => self
                        .permanent_object(*id)
                        .map_or_else(|| "target".into(), |obj| self.observed_object_name(obj)),
                    Some(Target::StackSpell(obj) | Target::GraveyardCard(obj)) => {
                        self.observed_object_name(*obj)
                    }
                    _ => "target".into(),
                };
                let rest = remaining - mode as i32;
                let target_number = next + 1;
                Some(format!(
                    "Assign {mode} to {target_name} (target {target_number}, {rest} remaining)"
                ))
            }
            _ if self.announces_x() => Some(format!("X = {mode}")),
            Some(Decision::PartitionPiles {
                looked,
                next,
                outcome: super::decision::PileOutcome::SacrificeChosen,
                ..
            }) => {
                let pile = ["1", "2"].get(mode)?;
                Some(format!(
                    "Put {} in pile {pile}",
                    self.observed_object_name(looked[*next])
                ))
            }
            Some(Decision::ChoosePile {
                looked,
                face_up,
                outcome: super::decision::PileOutcome::SacrificeChosen,
                ..
            }) => {
                let pile = ["1", "2"].get(mode)?;
                let names = super::decision::pile_members(looked, face_up, mode)
                    .map(|object| self.observed_object_name(object))
                    .collect::<Vec<_>>();
                Some(if names.is_empty() {
                    format!("Sacrifice empty pile {pile}")
                } else {
                    format!("Sacrifice pile {pile} ({})", names.join(", "))
                })
            }
            Some(Decision::PartitionPiles {
                looked,
                next,
                public,
                ..
            }) => {
                let labels = if *public {
                    ["first", "second"]
                } else {
                    ["face-up", "face-down"]
                };
                let pile = labels.get(mode)?;
                Some(format!(
                    "Put {} in the {pile} pile",
                    self.observed_object_name(looked[*next])
                ))
            }
            Some(Decision::ChoosePile {
                looked,
                face_up,
                outcome: super::decision::PileOutcome::ExileTurnFaceUp,
                ..
            }) => {
                let pile = ["first", "second"].get(mode)?;
                let names = super::decision::pile_members(looked, face_up, mode)
                    .map(|object| self.observed_object_name(object))
                    .collect::<Vec<_>>();
                Some(if names.is_empty() {
                    format!("Turn empty {pile} pile face up")
                } else {
                    format!("Turn {pile} pile face up ({})", names.join(", "))
                })
            }
            Some(Decision::ChoosePile {
                looked,
                face_up,
                public: true,
                ..
            }) => {
                let pile = ["first", "second"].get(mode)?;
                let names = super::decision::pile_members(looked, face_up, mode)
                    .map(|object| self.observed_object_name(object))
                    .collect::<Vec<_>>();
                Some(if names.is_empty() {
                    format!("Choose empty {pile} pile")
                } else {
                    format!("Choose {pile} pile ({})", names.join(", "))
                })
            }
            Some(Decision::ChoosePile {
                looked, face_up, ..
            }) => Some(match mode {
                0 if face_up.is_empty() => "Choose empty face-up pile".into(),
                0 => format!(
                    "Choose face-up pile ({})",
                    face_up
                        .iter()
                        .map(|id| self.observed_object_name(*id))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                1 => {
                    let count = looked.len() - face_up.len();
                    let unit = if count == 1 { "card" } else { "cards" };
                    format!("Choose face-down pile ({count} {unit})")
                }
                _ => return None,
            }),
            Some(Decision::ChooseConniver { candidates, .. }) => Some(format!(
                "Have {} connive next",
                self.observed_object_name(*candidates.get(mode)?)
            )),
            Some(Decision::OrderMeldedCards { cards, .. }) => {
                let card = self.state.cards[*cards.get(mode)?];
                Some(format!(
                    "Place {} first",
                    default_content_pack().definition(card.definition)?.name
                ))
            }
            Some(Decision::AllocateRedirection(allocation)) => {
                let name_of = |target| match target {
                    crate::flow::proposed_event::ProposedDamageTarget::Player(player) => {
                        self.state.players[player.0].name.to_string()
                    }
                    crate::flow::proposed_event::ProposedDamageTarget::Object(object) => {
                        self.observed_object_name(object)
                    }
                };
                Some(format!(
                    "{}: Redirect {mode} of {} damage dealt to {} to {}",
                    self.observed_object_name(allocation.source),
                    allocation.current()?.amount,
                    name_of(allocation.current()?.target),
                    name_of(allocation.destination),
                ))
            }
            Some(Decision::OrderReplacement { candidates, .. }) => {
                let candidate = candidates.get(mode)?;
                let name = candidate
                    .source_definition
                    .and_then(|definition| default_content_pack().definition(definition))
                    .map_or_else(
                        || {
                            self.spell_on_stack(candidate.source()).map_or_else(
                                || self.observed_object_name(candidate.source()),
                                |spell| self.state[spell.object].name.to_string(),
                            )
                        },
                        |definition| definition.name.to_string(),
                    );
                Some(match candidate.redirect_destination() {
                    Some((crate::state::card::RedirectTarget::ExactPlayer(player), amount)) => {
                        format!(
                            "{name}: Redirect the next {amount} damage to {}",
                            self.state.players[player.0].name
                        )
                    }
                    Some((crate::state::card::RedirectTarget::Exact(dest), amount)) => format!(
                        "{name}: Redirect the next {amount} damage to {}",
                        self.observed_object_name(dest)
                    ),
                    _ => format!("{name}: {}", candidate.description()),
                })
            }
            Some(Decision::OrderEntryChoices { questions, .. }) => {
                let card = self.state.entry_object(questions.get(mode)?.entrant());
                Some(format!("Choose for {}", card.name))
            }
            Some(Decision::ChooseEntryValue {
                question, scope, ..
            }) => {
                use crate::state::{card::ValueChoiceKind, mana::Color};
                Some(match (&question.kind, scope.option(mode)?) {
                    (ValueChoiceKind::Opponent, NameOption::Name(_)) => "Choose opponent".into(),
                    (ValueChoiceKind::Player, NameOption::Name(row)) => if row == 0 {
                        "Choose yourself"
                    } else {
                        "Choose opponent"
                    }
                    .into(),
                    (ValueChoiceKind::Color, NameOption::Name(row)) => {
                        format!("Choose {:?}", Color::COLORS[row])
                    }
                    (ValueChoiceKind::ColorOrColorless, NameOption::Name(row)) => {
                        format!("Choose {:?}", Color::COLORS_OR_COLORLESS[row])
                    }
                    (ValueChoiceKind::PlayerCountersToPay(kind), NameOption::Name(row)) => {
                        format!("Pay {row} {} counters", kind.name())
                    }
                    (kind, NameOption::Name(row)) if !kind.creature_types().is_empty() => {
                        format!("Choose {}", kind.creature_types()[row])
                    }
                    (ValueChoiceKind::Number { min, .. }, NameOption::Name(row)) => {
                        format!("Choose {}", usize::from(*min) + row)
                    }
                    (ValueChoiceKind::LifeToPay, NameOption::Name(row)) => {
                        format!("Pay {row} life")
                    }
                    (ValueChoiceKind::Riot, NameOption::Name(row)) => if row == 0 {
                        "Riot: +1/+1 counter"
                    } else {
                        "Riot: haste"
                    }
                    .into(),
                    (
                        kind @ (ValueChoiceKind::NoncreatureCardType | ValueChoiceKind::CardType),
                        NameOption::Name(row),
                    ) => {
                        format!("Choose {:?}", kind.card_types()[row])
                    }
                    (ValueChoiceKind::BasicLandType, NameOption::Name(row)) => {
                        format!("Choose {}", crate::state::subtype::BASIC_LAND_TYPES[row])
                    }
                    (ValueChoiceKind::Parity, NameOption::Name(row)) => {
                        match crate::state::permanent::Parity::ALL[row] {
                            crate::state::permanent::Parity::Odd => "Choose odd".into(),
                            crate::state::permanent::Parity::Even => "Choose even".into(),
                        }
                    }
                    (ValueChoiceKind::AnchorWord(words), NameOption::Name(row)) => {
                        format!("Choose {}", words[row])
                    }
                    (ValueChoiceKind::PlayerCountersToPay(kind), NameOption::Group(group)) => {
                        format!(
                            "Pay {} through {} {} counters",
                            group.start,
                            group.end - 1,
                            kind.name()
                        )
                    }
                    (ValueChoiceKind::LifeToPay, NameOption::Group(group)) => {
                        format!("Pay {} through {} life", group.start, group.end - 1)
                    }
                    (kind, NameOption::Group(group)) if !kind.creature_types().is_empty() => {
                        format!(
                            "Types {} through {}",
                            kind.creature_types()[group.start],
                            kind.creature_types()[group.end - 1]
                        )
                    }
                    _ => return None,
                })
            }
            Some(Decision::NameCard { names, scope, .. }) => match names.option(*scope, mode)? {
                NameOption::Group(group) => {
                    let [first, last] = names.bounds(group);
                    let label = match group.filter {
                        NameFilter::Any => "Names",
                        NameFilter::ArtifactOnly => "Artifact names",
                        NameFilter::Nonland => "Nonland names",
                        NameFilter::Land => "Land names",
                    };
                    Some(format!(
                        "{label} {} through {}",
                        names.get(first)?.name,
                        names.get(last)?.name
                    ))
                }
                NameOption::Name(row) => Some(format!("Name {}", names.get(row)?.name)),
            },
            Some(Decision::ManaSpend { player, cost, .. }) => {
                let choices = self.mana_spend_choices(*player, cost);
                let choice = choices.get(mode)?;
                let unit = &choice.unit;
                // Non-step expiry (`EndOfCombat`, `EndOfTurn`) is already written by
                // `mana_description`; add the explicit step-end label only for step mana.
                let expiry = if unit
                    .classes()
                    .iter()
                    .any(|(class, _)| class.expiry != crate::state::mana::ManaExpiry::Step)
                {
                    ""
                } else {
                    " (expires at step end)"
                };
                let source = choice.pool_index.map_or_else(String::new, |_| {
                    self.mana_spend_origin(*player, choice).map_or_else(
                        || " with no source".into(),
                        |origin| format!(" from {}", self.observed_object_name(origin.object)),
                    )
                });
                Some(format!("Spend {}{source}{expiry}", mana_description(unit)))
            }
            Some(Decision::ManaChoice { choices, .. }) => mana_label(choices.get(mode)?),
            Some(Decision::EachPlayerMay { effects, .. }) if mode == 0 => {
                Some(self.resolving_effects_description(effects))
            }
            Some(Decision::ChooseOption { options, .. }) => match options.get(mode)?.as_slice() {
                [] => Some("Decline".into()),
                [Effect::AddMana { mana, .. }] => mana_label(mana),
                // "Put N +1/+1 counters on [it]" names the exact object (endure).
                [Effect::PutCounters {
                    on: crate::state::ability::ObjectSelector::Remembered,
                    kind,
                    amount: EffectValue::Fixed(amount),
                }] => {
                    let frame = &self.state.suspended_decision.as_ref()?.execution;
                    let object = frame.scope().remembered.first()?.object;
                    Some(format!(
                        "Put {amount} {} counter{} on {}",
                        counter_description(*kind),
                        if *amount == 1 { "" } else { "s" },
                        self.state[object].name
                    ))
                }
                [Effect::CreateToken {
                    token,
                    count: EffectValue::Fixed(1),
                    tapped,
                    tapped_and_attacking,
                    base_pt: None,
                    attach_to: None,
                    attacking: false,
                    blocking: None,
                }] => Some(token_creation_description(
                    "a",
                    false,
                    token,
                    *tapped,
                    *tapped_and_attacking,
                )),
                [Effect::Move {
                    to: ZoneType::Library,
                    library_end: Some(end),
                    ..
                }] => Some(match end {
                    LibraryEnd::Top => "On top".into(),
                    LibraryEnd::Bottom => "On the bottom".into(),
                    LibraryEnd::BottomRandom => "On the bottom in a random order".into(),
                    LibraryEnd::FromTop(2) => "Second from the top".into(),
                    LibraryEnd::FromTop(n) => format!("{n} from the top"),
                }),
                [Effect::SelectObjects {
                    from: crate::state::ability::ObjectSelector::Zone(ZoneType::Library),
                    ..
                }] => Some("Search your library".into()),
                [Effect::RemoveCounters {
                    chosen: Some(kind), ..
                }] => Some(format!("Remove a {} counter", counter_description(*kind))),
                effects => Some(self.resolving_effects_description(effects)),
            },
            Some(_) => None,
            None => {
                if let Some((
                    player,
                    payment,
                    CostComponent::RemoveCounters {
                        choosing_from: Some(object),
                        ..
                    },
                )) = self.paying()
                {
                    let kind = self
                        .announced_counter_choices(player, payment, *object)
                        .into_iter()
                        .find(|kind| *kind as usize == mode)?;
                    return Some(format!(
                        "Remove a {} counter from {}",
                        counter_description(kind),
                        self.observed_object_name(*object)
                    ));
                }
                if let Some((_, _, CostComponent::TapPays { tapped, options })) = self.paying() {
                    return Some(format!(
                        "{} pays {}",
                        self.observed_object_name(*tapped),
                        tap_payments_text(std::slice::from_ref(
                            options.iter().find(|paid| paid.mode() == mode)?
                        ))
                    ));
                }
                if let Some(PendingChoice::AdditionalCost {
                    object, ref cast, ..
                }) = self.pending_choice
                {
                    return self
                        .spell_cost_branches(object, cast)
                        .get(mode)
                        .map(|parts| CostComponent::branch_label(parts));
                }
                let hybrid_options = match &self.pending_choice {
                    Some(PendingChoice::AnnounceHybrid {
                        player,
                        object,
                        cast,
                    }) => self.hybrid_options(*player, *object, cast),
                    Some(PendingChoice::ActivationHybrid {
                        ability, hybrid, ..
                    }) => Self::activation_hybrid_options(ability, *hybrid),
                    _ => None,
                };
                if let Some(options) = hybrid_options {
                    use crate::state::mana::Color;
                    let symbol = |(color, amount): (Color, u8)| {
                        if color == Color::Generic {
                            amount.to_string()
                        } else {
                            color.symbol().to_string()
                        }
                    };
                    return Some(format!(
                        "Choose {{{}}} for {{{}/{}}}",
                        symbol(*options.get(mode)?),
                        symbol(options[if options[1].0 == Color::Generic { 1 } else { 0 }]),
                        symbol(options[if options[1].0 == Color::Generic { 0 } else { 1 }]),
                    ));
                }
                if let Some((_, _, CostComponent::BeholdChosenType { .. })) = self.paying() {
                    return Some(match self.behold_type_option(mode)? {
                        BeholdTypeOption::Type(name) => format!("Choose {name}"),
                        BeholdTypeOption::Group(_, [first, last]) => {
                            format!("Types {first} through {last}")
                        }
                    });
                }
                if let Some((_, _, CostComponent::AnyOf(branches))) = self.paying() {
                    return branches
                        .get(mode)
                        .map(|parts| CostComponent::branch_label(parts));
                }
                if let Some(PendingChoice::ActivationMode(t)) = &self.pending_choice {
                    return Some(effects_description(
                        t.ability.effects.modes()?.modes.get(mode)?,
                    ));
                }
                if let Some(PendingChoice::SpellMode {
                    object,
                    cast,
                    chosen_modes,
                    ..
                }) = &self.pending_choice
                {
                    let rule = cast.spell(&self.state[*object]).spell_modes()?;
                    let mut description = effects_description(rule.modes.get(mode)?);
                    if let Some(weight) = rule.pawprints.get(mode) {
                        description =
                            format!("{} — {description}", "{P}".repeat(usize::from(*weight)));
                    }
                    return Some(
                        match rule
                            .escalate
                            .as_deref()
                            .filter(|_| !chosen_modes.is_empty())
                        {
                            Some(cost) => {
                                format!("{} — {description}", printed_cost_description(cost))
                            }
                            None => description,
                        },
                    );
                }
                let trigger = self.state.trigger_placement.as_ref()?.placing.as_ref()?;
                Some(effects_description(
                    self.pending_mode_rule(trigger)?.modes.get(mode)?,
                ))
            }
        }
    }

    fn library_plays<'a>(
        &'a self,
        player: PlayerId,
        rules: &'a PlayerPlayRules,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        let library_top = [player, PlayerId(1 - player.0)].into_iter().filter_map(move |owner| {
            rules.play_permissions.iter().any(|entry| {
                entry.ability.from.places().iter().any(|place| {
                    matches!(*place, PlayScope::LibraryTop { owner: who } if who.includes(entry.controller, owner))
                })
            }).then(|| self.library_top_card(owner)).flatten()
        });
        library_top.map(|card| self.state.object_of(card))
    }

    pub(crate) fn compute_player_actions(&self, player: PlayerId) -> Vec<Action> {
        self.priority_actions(player, false)
    }

    fn hidden_agenda(&self, object: ObjectId, player: PlayerId) -> bool {
        let record = &self.state[object];
        let printed = record.retained_base().1;
        record.is_card()
            && record.owner == player
            && record.is_face_down()
            && printed.types.is_conspiracy()
            && printed
                .keywords
                .has(crate::state::card::Keyword::HiddenAgenda)
    }

    pub(super) fn priority_actions(&self, player: PlayerId, skip_forced_pass: bool) -> Vec<Action> {
        let mode = self.mana_float_mode(player);
        let board = self.layer_board();
        let lock = self.priority_activation_lock(player, Some(&board));
        let locked = lock != ActivationLock::None;
        let rules = &board.play_rules[player.0];
        let mut spell_spends = false;
        let mut actions = Vec::new();
        let mut offer = |action, mana_value, cast: &CastChoices| {
            if mode == ManaFloats::Usable && !spell_spends {
                if let Action::CastSpell { object, .. } = action {
                    let spell = cast.spell(&self.state[object]);
                    spell_spends = mana_value > 0
                        || self.cast_needs_x_before_costs(object, cast)
                        || spell
                            .additional_costs
                            .iter()
                            .any(AdditionalCost::may_spend_mana)
                        || spell.spell_modes().is_some_and(|modes| {
                            modes.costs.iter().any(|cost| cost.mana_value > 0)
                                || modes
                                    .escalate
                                    .as_deref()
                                    .is_some_and(PaymentCost::may_spend_mana)
                        });
                }
            }
            actions.push(action);
        };
        // Collect card activations during the same visit as casts. Their
        // public action indices follow every cast and battlefield activation.
        let mut card_activations = Vec::new();
        let mut foretells = Vec::new();
        let mut plots = Vec::new();
        let sorcery_timing = self.can_cast_sorceries(player);
        let can_plot = sorcery_timing && self.state.priority.holder == player;
        let mut offer_plot = |object, granted, cost: Option<&ManaCost>| {
            if cost.is_some_and(|cost| self.can_pay_mana_cost(player, cost)) {
                plots.push(Action::Plot {
                    player,
                    object,
                    granted,
                });
            }
        };
        let grants = &self.state.cast_permissions.grants;
        let mut graveyard_grants = false;
        let mut exile = ExilePlays::default();
        let mut flash_permission = rules
            .play_permissions
            .iter()
            .any(|entry| entry.ability.terms.flash);
        for grant in grants {
            if self.grant_player(grant) != Some(player) {
                continue;
            }
            flash_permission |= grant.terms.flash;
            match self.state.zones.zone_of(grant.object) {
                Some(ZoneType::Graveyard) => graveyard_grants = true,
                Some(ZoneType::Exile) => exile.insert(grant.object),
                _ => {}
            }
        }
        let window = PriorityWindow {
            player,
            rules,
            locked,
            sorcery_timing,
            hand_barred: self.cant_play_from_hand_on(&board, player),
            can_sneak: self.can_sneak(player),
            flash_permission,
            next_creature_flash: Default::default(),
            land_available: Default::default(),
            hand_cast: CastChoices::default(),
            grants,
            by_object: Default::default(),
        };
        for zone in [ZoneType::Hand, ZoneType::Graveyard] {
            let scavenge_grants = if zone == ZoneType::Graveyard
                && rules.scavenge_grants > 0
                && !locked
                && sorcery_timing
            {
                rules.scavenge_grants
            } else {
                0
            };
            for holder in [player, self.next_player(player)] {
                let zone_permission = rules.play_permissions.iter().any(|entry| {
                    entry.ability.from.places().iter().any(|place| {
                        matches!(*place, PlayScope::Zone { zone: from, owner }
                            if from == zone && (holder == player || owner.includes(entry.controller, holder)))
                    })
                });
                if holder != player && !zone_permission {
                    continue;
                }
                if zone == ZoneType::Graveyard
                    && !zone_permission
                    && scavenge_grants == 0
                    && !graveyard_grants
                    && !self.state.effects.has_card_ability()
                    && !self.state.has_printed_priority(zone, holder)
                {
                    continue;
                }
                let own_hand = zone == ZoneType::Hand && holder == player;
                for (object, card) in self
                    .state
                    .zones
                    .zone_objects(zone, holder)
                    .card_objects(&self.state.objects)
                {
                    let definition = &self.state[object];
                    if zone == ZoneType::Hand
                        || zone_permission
                        || (graveyard_grants && window.grants_on(object).next().is_some())
                        || definition
                            .play_permissions()
                            .any(|play| play.from.places().contains(&PlayScope::ThisCard(zone)))
                    {
                        self.priority_actions_for_object(&window, object, own_hand, &mut offer);
                    }
                    if own_hand && !definition.statics.is_empty() {
                        if self.can_foretell_from_hand(player, object) {
                            foretells.push(Action::Foretell { player, object });
                        }
                        if can_plot {
                            offer_plot(
                                object,
                                false,
                                self.plot_cost(player, object, false).as_ref(),
                            );
                        }
                    }
                    if holder == player
                        && ((scavenge_grants > 0 && definition.types.is_creature())
                            || definition
                                .activated_abilities
                                .iter()
                                .any(|ability| ability.zone.zone() == zone)
                            || self
                                .state
                                .effects
                                .card_abilities_on(object)
                                .next()
                                .is_some())
                    {
                        self.append_priority_card_abilities(
                            player,
                            (object, card),
                            zone,
                            lock.max(self.source_activation_lock_on(&board, object)),
                            scavenge_grants,
                            &mut card_activations,
                        );
                    }
                }
            }
        }
        if can_plot && rules.plot_library_top {
            if let Some(object) = self.state.zones.top(ZoneType::Library, player) {
                let printed = self.plot_cost(player, object, false);
                let granted = self.plot_cost(player, object, true);
                offer_plot(object, false, printed.as_ref());
                // CR 702.170f: equal prices give one choice.
                if granted != printed {
                    offer_plot(object, true, granted.as_ref());
                }
            }
        }
        let printed_exile = self.state.has_printed_priority(ZoneType::Exile, player);
        if printed_exile || self.state.effects.has_card_ability() {
            for pair in self
                .state
                .zones
                .zone_objects(ZoneType::Exile, player)
                .card_objects(&self.state.objects)
            {
                self.append_priority_card_abilities(
                    player,
                    pair,
                    ZoneType::Exile,
                    lock.max(self.source_activation_lock_on(&board, pair.0)),
                    0,
                    &mut card_activations,
                );
            }
        }
        if !rules.play_permissions.is_empty()
            && rules.play_permissions.iter().any(|entry| {
                entry
                    .ability
                    .from
                    .places()
                    .contains(&PlayScope::OutsideGame)
            })
        {
            for object in self.outside_game_candidates(
                player,
                &crate::state::predicate::CardPredicate::default(),
                crate::flow::statics::Asker::Rules,
            ) {
                self.priority_actions_for_object(&window, object, false, &mut offer);
            }
        }
        if !rules.play_permissions.is_empty() || printed_exile {
            for object in self.static_exile_plays(player, rules) {
                exile.insert(object);
            }
        }
        for &object in &exile.objects {
            self.priority_actions_for_object(&window, object, false, &mut offer);
        }
        if !rules.play_permissions.is_empty() {
            for object in self.library_plays(player, rules) {
                self.priority_actions_for_object(&window, object, false, &mut offer);
            }
        }
        let mut floats = Vec::new();
        self.append_priority_activations(player, mode, lock, &board, &mut actions, &mut floats);
        actions.extend(card_activations);
        // CR 116.2j, 905.4a — reveal at priority without paying mana.
        for &object in self
            .state
            .zones
            .zone_objects(ZoneType::Command, player)
            .iter()
        {
            if self.hidden_agenda(object, player) {
                actions.push(Action::TurnFaceUp { player, object });
            }
        }
        if sorcery_timing && !locked {
            debug_assert!(
                self.pool_has_rooms
                    || !self
                        .iter_battlefield_permanents(player)
                        .any(|id| self.state[self.live_permanent(id).object]
                            .copiable_face()
                            .is_room_card())
            );
            if self.pool_has_rooms {
                self.append_door_unlocks(player, &mut actions);
            }
        }
        if let Some(object) = self.take_companion_offer(player) {
            actions.push(Action::TakeCompanion { player, object });
        }
        actions.extend(foretells);
        actions.extend(plots);
        debug_assert!(
            self.pool_morph_or_suspend
                || self
                    .state
                    .zone_cards(ZoneType::Hand, player)
                    .all(|card| self.state[self.state.object_of(card)].suspend().is_none())
        );
        if self.pool_morph_or_suspend {
            actions.extend(
                self.state
                    .zone_cards(ZoneType::Hand, player)
                    .filter(|card| self.can_suspend(player, *card, locked))
                    .map(|card| Action::Suspend {
                        player,
                        object: self.state.object_of(card),
                    }),
            );
        }
        if !mode.is_off()
            && self.life_to_mana_permission(player).is_some()
            && self.life_budget(player).can_pay(1)
        {
            floats.push(Action::PayLifeToAddMana { player });
        }
        match mode {
            ManaFloats::Off => {}
            ManaFloats::Usable
                if !spell_spends
                    && !actions
                        .iter()
                        .chain(&floats)
                        .any(|action| self.activation_spends_mana(action)) =>
            {
                self.usable_floats_without_spend(player, &mut floats);
            }
            _ => self.append_mana_floats(player, &mut floats),
        }
        // A float alone keeps the window open. Only a forced pass can
        // leave the action vector unallocated.
        if skip_forced_pass && actions.is_empty() && floats.is_empty() {
            return actions;
        }
        actions.push(Action::PassPriority { player });
        actions.extend(floats);
        actions
    }

    /// Inspect costs only for actions already admitted in this priority window.
    fn activation_spends_mana(&self, action: &Action) -> bool {
        let spends = |cost: &ManaCost| cost.mana_value > 0 || cost.x > 0;
        match *action {
            Action::ActivateAbility {
                permanent,
                ability_index,
                ..
            } => self
                .characteristics(permanent)
                .activated_abilities
                .get(ability_index)
                .is_some_and(|ability| spends(&ability.mana_cost)),
            Action::ActivateCardAbility {
                object,
                ability_index,
                player,
            } => self.state.card_id(object).is_some_and(|card| {
                self.card_ability_in_zone(player, card, ability_index)
                    .is_some_and(|ability| {
                        spends(&self.card_activation_cost(player, card, &ability))
                    })
            }),
            Action::UnlockDoor { object, door, .. } => self
                .locked_door_cost(object, door)
                .is_some_and(|cost| cost.mana_value > 0),
            Action::TurnFaceUp { object, .. } => self
                .turn_up_mana_costs(object)
                .any(|cost| cost.mana_value > 0),
            Action::Foretell { .. } | Action::TakeCompanion { .. } | Action::Plot { .. } => true,
            Action::Suspend { .. } => true,
            _ => false,
        }
    }

    /// The mana costs that turn this face-down permanent face up, cheapest
    /// rule first: its morph or disguise cost (CR 702.37e, 702.168e) and, for a manifested creature
    /// card, its mana cost (CR 701.40b). A manifested morph card has both
    /// (CR 701.40c).
    pub(crate) fn turn_up_mana_costs(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = ManaCost> + '_ {
        self.turn_up_prices(object, None)
    }

    fn turn_up_prices<'a>(
        &'a self,
        object: ObjectId,
        mut counts: Option<&'a mut DisguiseCounts>,
    ) -> impl Iterator<Item = ManaCost> + 'a {
        let card = &self.state[object];
        let permanent = self
            .state
            .permanent_of(object)
            .filter(|_| card.is_face_down())
            .and_then(|id| self.state.permanents[id].as_ref().map(|p| (id, p)));
        permanent.into_iter().flat_map(move |(id, permanent)| {
            let (_, printing) = card.retained_base();
            let face_down_cost = printing
                .face_down_cost()
                .filter(|_| !self.loses_turn_up_ability(id, object))
                .map(|cost| {
                    self.price_turn_up_cost(
                        object,
                        permanent.controller,
                        printing,
                        cost.clone(),
                        counts.as_deref_mut(),
                    )
                });
            // CR 701.40c: the manifest route always uses the printed mana cost.
            let manifest = printing.mana_cost.as_ref().filter(|_| {
                permanent.spell_entry.is_none()
                    && !permanent.plain_face_down_entry
                    && printing.types.is_creature()
            });
            let is_creature = self.characteristics(id).is_creature();
            face_down_cost
                .into_iter()
                .chain(manifest.cloned())
                .map(move |cost| ManaCost {
                    purpose: SpendingContext::TurnFaceUp { is_creature },
                    ..cost
                })
        })
    }

    // CR 702.37e, 702.168e judge ability loss face up. A creature-only
    // effect can stop applying as a noncreature turns up.
    fn loses_turn_up_ability(&self, id: PermanentId, object: ObjectId) -> bool {
        use crate::state::effect::Modification;
        let may_lose = !self.characteristics(id).keeps_printed_abilities()
            || self.layer_board().removes_abilities
            || self.effects_on(id).any(|effect| {
                matches!(
                    effect.modification,
                    Modification::LoseAllAbilities
                        | Modification::LoseNonManaAbilities
                        | Modification::SetBasicLandType(_)
                        | Modification::SetChosenBasicLandType
                )
            });
        if !may_lose {
            return false;
        }
        // With no attachments, an attached-only static has no recipient.
        // Check the actual face that will appear, including its own statics.
        if self.layer_board().only_creature_ability_loss
            && self.state[object].masked_copy().is_none()
            && !self.is_phased_out(id)
        {
            if let Some(face) = self.state[object].face_under_mask().filter(|face| {
                face.statics.iter().all(|ability| match ability {
                    StaticAbility::Morph(_) | StaticAbility::Disguise(_) => true,
                    StaticAbility::Continuous(effect) => {
                        matches!(effect.scope, crate::state::card::StaticScope::Attached)
                    }
                    _ => false,
                })
            }) {
                let loses = face.types.is_creature();
                debug_assert_eq!(loses, self.face_up_loses_abilities(id, object));
                return loses;
            }
        }
        self.face_up_loses_abilities(id, object)
    }

    fn face_up_loses_abilities(&self, id: PermanentId, object: ObjectId) -> bool {
        let mut face_up = self.fork_observed();
        face_up.state[object].turn_face_up();
        !face_up.characteristics(id).keeps_printed_abilities()
    }

    /// Only the Room's controller can pay to unlock a door (CR 709.5e).
    pub(crate) fn locked_door_cost(&self, object: ObjectId, door: RoomDoor) -> Option<ManaCost> {
        let permanent = self.state.permanents[self.state.permanent_of(object)?].as_ref()?;
        if permanent.has_designation(door.designation()) {
            return None;
        }
        let (left, right) = self.state[object].copiable_face().split_halves()?;
        let half = match door {
            RoomDoor::Left => left,
            RoomDoor::Right => right,
        };
        let cost = ManaCost {
            purpose: SpendingContext::UnlockDoor,
            ..half.mana_cost.clone()?
        };
        let board = self.layer_board();
        let rules = &board.play_rules[permanent.controller.0];
        Some(rules.unlock_costs.price(self, cost))
    }

    /// CR 709.5e: offer each affordable locked door of the player's Rooms.
    fn append_door_unlocks(&self, player: PlayerId, actions: &mut Vec<Action>) {
        for id in self.iter_battlefield_permanents(player) {
            let object = self.live_permanent(id).object;
            if !self.state[object].copiable_face().is_room_card() {
                continue;
            }
            for door in RoomDoor::ALL {
                if self
                    .locked_door_cost(object, door)
                    .is_some_and(|cost| self.can_pay_mana_cost(player, &cost))
                {
                    actions.push(Action::UnlockDoor {
                        player,
                        object,
                        door,
                    });
                }
            }
        }
    }

    // CR 107.3: a cloaked creature's fixed mana cost cannot pay a positive
    // X announced for its disguise cost.
    fn turn_up_costs_at<'a>(
        &'a self,
        object: ObjectId,
        x: u8,
        counts: Option<&'a mut DisguiseCounts>,
    ) -> impl Iterator<Item = ManaCost> + 'a {
        self.turn_up_prices(object, counts)
            .filter(move |cost| x == 0 || cost.x > 0)
            .map(move |mut cost| {
                cost.announce_x(x);
                cost
            })
    }

    fn can_pay_turn_up_x(
        &self,
        player: PlayerId,
        object: ObjectId,
        x: u8,
        counts: Option<&mut DisguiseCounts>,
    ) -> bool {
        self.turn_up_costs_at(object, x, counts).any(|cost| {
            self.can_pay_mana_cost(player, &cost)
                || self.offers_life_for_mana(player, &cost)
                    && self.can_pay_with_mana_abilities(player, &cost, None)
        })
    }

    /// The values of X whose turn-up cost the player can pay.
    fn legal_turn_up_x_values(
        &self,
        player: PlayerId,
        object: ObjectId,
    ) -> impl Iterator<Item = u8> + '_ {
        (0..=u8::MAX).take_while(move |&x| self.can_pay_turn_up_x(player, object, x, None))
    }

    fn choose_turn_up_x_action(&mut self, player: PlayerId, x: usize) -> Result<(), AgentError> {
        let Some(PendingChoice::TurnFaceUpX {
            player: chooser,
            object,
        }) = self.pending_choice
        else {
            return Err(AgentError("no value of X is pending".into()));
        };
        let x = u8::try_from(x).map_err(|_| AgentError("illegal value of X".into()))?;
        if chooser != player || !self.can_pay_turn_up_x(player, object, x, None) {
            return Err(AgentError("illegal value of X".into()));
        }
        self.pay_turn_up_cost(player, object, x)?;
        self.pending_choice = None;
        Ok(())
    }

    fn pay_turn_up_cost(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        x: u8,
    ) -> Result<(), AgentError> {
        let cost = {
            let mut costs = self
                .turn_up_costs_at(object, x, None)
                .map(CostComponent::mana);
            let first = costs
                .next()
                .ok_or_else(|| AgentError("no turn-up cost".into()))?;
            match costs.next() {
                None => first,
                Some(second) => CostComponent::AnyOf(vec![vec![first], vec![second]]),
            }
        };
        self.suspend_special_action_payment(
            player,
            object,
            cost,
            super::decision::RootCompletion::TurnFaceUp {
                object,
                x,
                turned: false,
            },
        );
        Ok(())
    }

    fn append_priority_activations(
        &self,
        player: PlayerId,
        mode: ManaFloats,
        lock: ActivationLock,
        board: &LayerBoard,
        actions: &mut Vec<Action>,
        floats: &mut Vec<Action>,
    ) {
        let limits = std::cell::LazyCell::new(|| self.activation_limits(player));
        // CR 602.2: offer the player's permanents first, then only abilities
        // on opposing permanents that any player may activate.
        let shared = board.shared_activations().iter().copied().filter(|&id| {
            lock != ActivationLock::All
                && !self.is_phased_out(id)
                && self.state.permanents[id]
                    .as_ref()
                    .is_some_and(|p| p.controller != player)
        });
        let controlled_sources = board.priority_sources[player.0].iter().copied();
        debug_assert!(controlled_sources.clone().eq(self
            .iter_battlefield_permanents(player)
            .filter(
                |&id| self.state[self.live_permanent(id).object].is_face_down()
                    || !board.view(id).activated_abilities.is_empty()
            )));
        let barred = self.has_activation_bars(board, player);
        let mut counts = DisguiseCounts::default();
        let mut last_target = None;
        for permanent_id in controlled_sources.chain(shared) {
            let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
                continue;
            };
            let controlled = permanent.controller == player;
            if controlled
                && self.state[permanent.object].is_face_down()
                && !self.has_restriction(
                    permanent_id,
                    crate::state::card::Restriction::CantTurnFaceUp,
                )
                && self.can_pay_turn_up_x(player, permanent.object, 0, Some(&mut counts))
            {
                actions.push(Action::TurnFaceUp {
                    player,
                    object: permanent.object,
                });
            }
            if lock == ActivationLock::All {
                continue;
            }
            let raw = board.view(permanent_id);
            if raw.activated_abilities.is_empty() {
                continue;
            }
            let lock = lock.max(self.source_activation_lock_on(board, permanent.object));
            if lock == ActivationLock::All
                || (barred && self.activation_barred_for(board, player, permanent_id))
            {
                continue;
            }
            let view = self.finalized_view(board, permanent.controller, permanent_id, raw);
            for (ability_index, ability) in view.activated_abilities.iter().enumerate() {
                if !controlled && !ability.restrictions.any_player_may_activate {
                    continue;
                }
                let source = ActivationSource::Permanent(permanent_id);
                if ability.zone != ActivationZone::Battlefield || lock.prohibits(ability) {
                    continue;
                }
                // Target availability prices every candidate host, so it runs
                // after the constant-time timing, usage and non-mana cost gates.
                let mut targets_available = || {
                    ability.announces_x()
                        || self.activation_targets_available(
                            player,
                            source,
                            ability_index,
                            ability,
                            i32::from(ability.x_min),
                            &mut last_target,
                        )
                };
                if self
                    .check_loyalty_timing(player, permanent_id, ability)
                    .is_err()
                    || self
                        .check_activation_terms(player, permanent.object, ability)
                        .is_err()
                    || !self.can_pay_ability_counters(player, permanent_id, ability)
                    || self.activation_used(permanent, ability, *limits)
                {
                    continue;
                }
                // CR 602.5d–e: price priority-only mana abilities like other
                // activations. They cannot fund a payment, including their own.
                let inline = ability.pays_inline();
                if inline && !ability.restrictions.requires_priority() {
                    if !mode.is_off()
                        && targets_available()
                        && self.can_activate_mana_ability(player, permanent_id, ability_index)
                    {
                        floats.push(Action::ActivateAbility {
                            player,
                            permanent: permanent_id,
                            ability_index,
                        });
                    }
                    continue;
                }
                if (ability.taps_source() && !self.permanent_can_pay_tap_cost(permanent_id))
                    || !self.can_pay_grantor(player, ability)
                    || !self.activation_costs_payable(player, permanent.object, ability)
                {
                    continue;
                }
                if ability.tap_power().is_some_and(|(power, toward)| {
                    self.crew_power_available(player, permanent_id, toward) < i64::from(power)
                }) || !targets_available()
                {
                    continue;
                }
                let affordable = if ability.announces_x() {
                    self.legal_activation_x_values(
                        player,
                        ActivationSource::Permanent(permanent_id),
                        ability_index,
                        ability,
                    )
                    .next()
                    .is_some()
                } else {
                    // The target check above priced each candidate after its reduction.
                    self.activation_priced_by_targets(player, ability)
                        || self.activation_payable(
                            player,
                            source,
                            ability_index,
                            ability,
                            ability.x_min,
                        )
                };
                if affordable {
                    let offers = if inline { &mut *floats } else { &mut *actions };
                    offers.push(Action::ActivateAbility {
                        player,
                        permanent: permanent_id,
                        ability_index,
                    });
                }
            }
        }
    }

    /// The caller is visiting this card in the player's hand or graveyard.
    fn append_priority_card_abilities(
        &self,
        player: PlayerId,
        (object, card): (ObjectId, CardId),
        zone: ZoneType,
        lock: ActivationLock,
        scavenge_grants: usize,
        actions: &mut Vec<Action>,
    ) {
        if lock == ActivationLock::All {
            return;
        }
        debug_assert_eq!(object, self.state.object_of(card));
        let source = ActivationSource::Card(card);
        for (ability_index, ability) in self.card_abilities(object, scavenge_grants).enumerate() {
            if ability.zone.zone() != zone
                || ability.hand_exile_mana().is_some() && self.mana_float_mode(player).is_off()
                || lock.prohibits(&ability)
                || self
                    .check_activation_terms(player, object, &ability)
                    .is_err()
                || !self.activation_costs_payable(player, object, &ability)
            {
                continue;
            }
            // Off the battlefield the action slot is the list position.
            let ability = &EffectiveActivation::printed(ability_index, ability.into_owned());
            let announceable = if ability.announces_x() {
                self.legal_activation_x_values(player, source, ability_index, ability)
                    .next()
                    .is_some()
            } else {
                self.activation_targets_available(
                    player,
                    source,
                    ability_index,
                    ability,
                    0,
                    &mut None,
                ) && self.activation_payable(player, source, ability_index, ability, 0)
            };
            if announceable {
                actions.push(Action::ActivateCardAbility {
                    player,
                    object,
                    ability_index,
                });
            }
        }
    }

    #[inline(always)]
    fn priority_actions_for_object<'a>(
        &'a self,
        window: &PriorityWindow<'a>,
        object: ObjectId,
        own_hand: bool,
        offer: impl FnMut(Action, u8, &CastChoices),
    ) {
        let card = &self.state[object];
        // Split spells are insets. Morph and transformed casting permissions
        // are static abilities. Reject a lone front before building routes.
        let front_only = card.inset.is_none() && !card.modal_back && card.statics.is_empty();
        if front_only {
            debug_assert!(card
                .cast_profiles(self.pool_morph_or_suspend)
                .eq([SpellProfile::Front]));
            if !window.face_available(self, card, card) {
                return;
            }
        }
        self.priority_play_routes(window, object, own_hand, front_only, offer);
    }

    #[inline(never)]
    fn priority_play_routes<'a>(
        &'a self,
        window: &PriorityWindow<'a>,
        object: ObjectId,
        own_hand: bool,
        front_only: bool,
        mut offer: impl FnMut(Action, u8, &CastChoices),
    ) {
        let player = window.player;
        let rules = window.rules;
        let card = &self.state[object];
        let mut consider =
            |face: &PrintedCharacteristics, cast: &CastChoices, named: bool, flash| {
                if !window.sorcery_timing
                    && !self.has_instant_timing_with_flash(player, object, cast, flash, Some(rules))
                {
                    return;
                }
                let profile = cast.profile;
                let route = named.then_some(cast.route.unwrap_or(PlayRoute::Hand));
                if face.types.is_land() {
                    offer(
                        Action::PlayLand {
                            profile,
                            player,
                            object,
                            route,
                        },
                        0,
                        cast,
                    );
                } else if let Some(value) =
                    self.castable_mana_value(player, object, cast, &rules.cast_prohibitions)
                {
                    offer(
                        Action::CastSpell {
                            profile,
                            player,
                            object,
                            route,
                            flash_cleanup_sacrifice: cast.flash_cleanup_sacrifice,
                        },
                        value,
                        cast,
                    );
                }
            };
        let hand_front = own_hand
            && !window.can_sneak
            && !window.hand_barred
            && rules.hand_route_only(player, card)
            && (window.sorcery_timing
                || (card.flash_surcharge().is_none()
                    && !card
                        .statics
                        .contains(&StaticAbility::FlashWithCleanupSacrifice)));
        if hand_front && card.split_halves().is_none() {
            if (front_only || window.face_available(self, card, card))
                && !self.cast_zone_prohibits(player, object, SpellProfile::Front, card)
            {
                consider(card, &window.hand_cast, false, false);
            }
            if front_only {
                return;
            }
        }
        for profile in card.cast_profiles(self.pool_morph_or_suspend) {
            if hand_front && profile == SpellProfile::Front {
                continue;
            }
            let Some(face) = spell_face(card, profile) else {
                continue;
            };
            if !front_only && !window.face_available(self, card, face) {
                continue;
            }
            // Name overlapping routes before testing affordability.
            let mut casts = self.permitted_priority_casts(
                player,
                object,
                profile,
                rules,
                window.hand_barred,
                window.grants_on(object),
            );
            let Some((first, flash)) = casts.next() else {
                continue;
            };
            let second = casts.next();
            consider(face, &first, second.is_some(), flash);
            if let Some((cast, flash)) = second {
                consider(face, &cast, true, flash);
                for (cast, flash) in casts {
                    consider(face, &cast, true, flash);
                }
            }
        }
    }

    /// Mana charged by a legal cast at the given choices, or None when modes,
    /// targets or resources prevent it. Timing, zone permission and the
    /// player-wide `nonmana_priority_locked` are the caller's.
    pub(crate) fn castable_mana_value(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        prohibitions: &[CastProhibition],
    ) -> Option<u8> {
        self.check_cast_start(player, object, cast, prohibitions)
            .ok()?;
        self.announced_cast(player, object, cast, |game, spell, cast| {
            if !game.free_cast_offered(player, spell, cast) {
                return game.cast_branch_cost(player, spell, cast, &[]);
            }
            let board = game.layer_board();
            let prohibitions = &board.play_rules[player.0].cast_prohibitions;
            let price =
                |choice: &CastChoices| game.cast_branch_cost(player, spell, choice, prohibitions);
            price(cast).or_else(|| price(&cast.clone().without_mana_cost()?))
        })
        .map(|cost| cost.mana_value)
    }

    fn activation_focus(&self, source: ActivationSource) -> Option<PublicId> {
        match source {
            ActivationSource::Permanent(id) => self.state.permanents[id].as_ref().map(|p| p.id),
            ActivationSource::Card(card) => Some(self.state[self.state.object_of(card)].id),
        }
    }

    pub(crate) fn pending_choice_action_space(&self) -> Option<ActionSpace> {
        let choice = self.pending_choice.as_ref()?;
        match choice {
            PendingChoice::Pay { player, payment } => {
                Some(self.payment_action_space(*player, payment))
            }
            PendingChoice::ActivatedTarget(targeting) => {
                self.activation_target_action_space(targeting)
            }
            PendingChoice::ActivationMode(t) => {
                let super::modes::ModeSelection::Choose(actions) = self.activation_mode_selection(
                    t.player,
                    t.source,
                    t.ability_index,
                    &t.ability,
                    t.x,
                    &t.bound.chosen_modes(),
                ) else {
                    return None;
                };
                Some(ActionSpace {
                    player: Some(t.player),
                    kind: ActionSpaceKind::Modal,
                    actions,
                    focus: vec![self.activation_focus(t.source)?],
                })
            }
            PendingChoice::SpellMode {
                player,
                object,
                cast,
                chosen_modes,
            } => {
                let super::modes::ModeSelection::Choose(actions) =
                    self.spell_mode_selection(*player, *object, cast, chosen_modes)
                else {
                    return None;
                };
                Some(ActionSpace {
                    player: Some(*player),
                    kind: ActionSpaceKind::Modal,
                    actions,
                    focus: vec![self.state[object].id],
                })
            }
            PendingChoice::AnnounceAdditionalCount {
                player,
                object,
                cast,
                slot,
            } => Some(x_action_space(
                *player,
                self.additional_count_options(*player, *object, cast, *slot)
                    .into_iter()
                    .map(i32::from),
                vec![self.state[object].id],
            )),
            PendingChoice::AnnounceX {
                player,
                object,
                cast,
            } => Some(x_action_space(
                *player,
                self.legal_x_values(*player, *object, cast, super::play::XAnnouncements::Menu)
                    .map(i32::from),
                vec![self.state[object].id],
            )),
            PendingChoice::ActivationX {
                player,
                source,
                ability_index,
                ability,
                ..
            } => Some(x_action_space(
                *player,
                self.legal_activation_x_values(*player, *source, *ability_index, ability),
                self.activation_focus(*source).into_iter().collect(),
            )),
            PendingChoice::TurnFaceUpX { player, object } => Some(x_action_space(
                *player,
                self.legal_turn_up_x_values(*player, *object).map(i32::from),
                vec![self.state[object].id],
            )),
            PendingChoice::AnnounceHybrid {
                player,
                object,
                cast,
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::Modal,
                actions: self
                    .payable_hybrid_options(*player, *object, cast)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(mode, payable)| {
                        payable.then_some(Action::ChooseMode {
                            player: *player,
                            mode,
                        })
                    })
                    .collect(),
                focus: vec![self.state[object].id],
            }),
            PendingChoice::ActivationHybrid {
                player,
                source,
                ability_index,
                ability,
                x,
                hybrid,
                ..
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::Modal,
                actions: self
                    .payable_activation_hybrid_options(
                        *player,
                        *source,
                        *ability_index,
                        ability,
                        *x,
                        *hybrid,
                    )
                    .into_iter()
                    .enumerate()
                    .filter_map(|(mode, payable)| {
                        payable.then_some(Action::ChooseMode {
                            player: *player,
                            mode,
                        })
                    })
                    .collect(),
                focus: self.activation_focus(*source).into_iter().collect(),
            }),
            PendingChoice::ActivationUnattach {
                player,
                source,
                options,
                ..
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::LookAndSelect,
                actions: options
                    .iter()
                    .map(|&object| Action::SelectCard {
                        player: *player,
                        object,
                    })
                    .collect(),
                focus: self.activation_focus(*source).into_iter().collect(),
            }),
            PendingChoice::AdditionalCost {
                player,
                object,
                cast,
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::Modal,
                actions: self
                    .spell_cost_options(*player, *object, cast)
                    .into_iter()
                    .map(|mode| Action::ChooseMode {
                        player: *player,
                        mode,
                    })
                    .collect(),
                focus: vec![self.state[object].id],
            }),
            PendingChoice::EmergeSacrifice {
                player,
                object,
                cast,
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::PayOrNot,
                actions: self
                    .emerge_options(*player, *object, cast)
                    .into_iter()
                    .map(|object| Action::SelectCard {
                        player: *player,
                        object,
                    })
                    .collect(),
                focus: vec![self.state[object].id],
            }),
            PendingChoice::Splice {
                player,
                object,
                cast,
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::PayOrNot,
                actions: self
                    .splice_options(*player, *object, cast)
                    .map(|(object, _)| Action::SelectCard {
                        player: *player,
                        object,
                    })
                    .chain([Action::Decline { player: *player }])
                    .collect(),
                focus: vec![self.state[*object].id],
            }),
            PendingChoice::HarmonizeTap {
                player,
                object,
                cast,
            } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::PayOrNot,
                actions: self
                    .harmonize_options(*player, *object, cast)
                    .into_iter()
                    .map(|tap| match tap.creature() {
                        Some(object) => Action::SelectCard {
                            player: *player,
                            object,
                        },
                        None => Action::Decline { player: *player },
                    })
                    .collect(),
                focus: vec![self.state[*object].id],
            }),
            PendingChoice::FreeCastChoice { player, object, .. }
            | PendingChoice::CastCostChoice { player, object, .. } => Some(ActionSpace {
                player: Some(*player),
                kind: ActionSpaceKind::PayOrNot,
                actions: vec![
                    Action::PayCost { player: *player },
                    Action::Decline { player: *player },
                ],
                focus: vec![self.state[object].id],
            }),
            PendingChoice::DivideAmount {
                player,
                slots,
                next,
                remaining,
                parent,
            } => {
                let rem_targets = (slots.len() - *next) as i32;
                let max_amt = (*remaining - (rem_targets - 1)).max(1);
                let focus = match parent.chosen().get(slots[*next]).copied() {
                    Some(Target::Permanent(id)) => self.state.permanents[id]
                        .as_ref()
                        .map(|perm| vec![perm.id])
                        .unwrap_or_default(),
                    Some(Target::StackSpell(obj) | Target::GraveyardCard(obj)) => {
                        vec![self.state[obj].id]
                    }
                    _ => Vec::new(),
                };
                Some(ActionSpace {
                    player: Some(*player),
                    kind: ActionSpaceKind::Modal,
                    actions: (1..=max_amt)
                        .map(|amt| Action::ChooseMode {
                            player: *player,
                            mode: amt as usize,
                        })
                        .collect(),
                    focus,
                })
            }
            PendingChoice::ChooseTargets {
                targeting,
                legal_targets,
            } => self.spell_target_action_space(targeting, legal_targets),
        }
    }

    /// The offers for the cost component being paid. Every legal way to pay
    /// it is offered; an object whose choice would leave the rest of the
    /// cost unpayable is not.
    fn payment_action_space(&self, player: PlayerId, payment: &Payment) -> ActionSpace {
        let select = |objects: Vec<ObjectId>| -> Vec<Action> {
            objects
                .into_iter()
                .map(|object| Action::SelectCard { player, object })
                .collect()
        };
        let permanents = |ids: Vec<PermanentId>| -> Vec<ObjectId> {
            ids.into_iter()
                .filter_map(|id| self.state.permanents[id].as_ref())
                .map(|permanent| permanent.object)
                .collect()
        };
        let source_focus = || -> Vec<PublicId> {
            match &payment.operation {
                Operation::Activation { source, .. } => {
                    self.activation_focus(*source).into_iter().collect()
                }
                Operation::Spell { object, .. } => vec![self.state[*object].id],
            }
        };
        let (kind, actions, focus) = match &payment.owed[0] {
            CostComponent::TapPower {
                power, selected, ..
            } => {
                let mut actions = select(permanents(
                    self.crew_candidates(player, payment, *power, selected, None)
                        .into_iter()
                        .map(|(id, _)| id)
                        .collect(),
                ));
                if *power <= 0 {
                    actions.push(Action::PayCost { player });
                }
                (ActionSpaceKind::LookAndSelect, actions, Vec::new())
            }
            CostComponent::ExileTotalManaValue { .. } => {
                let mut actions = select(self.exile_total_choices(player, payment, None));
                if payment.exile_total_complete() {
                    actions.push(Action::PayCost { player });
                }
                (ActionSpaceKind::LookAndSelect, actions, Vec::new())
            }
            CostComponent::Tap(cost, toward) => (
                ActionSpaceKind::LookAndSelect,
                select(permanents(
                    self.tap_payment_choices(player, payment, cost, *toward),
                )),
                Vec::new(),
            ),
            CostComponent::Discard | CostComponent::DiscardMatching(_) => (
                ActionSpaceKind::Discard,
                select(self.announced_discard_candidates(player, payment)),
                Vec::new(),
            ),
            component @ (CostComponent::Exile { .. }
            | CostComponent::RemoveCounters {
                choosing_from: None,
                ..
            }
            | CostComponent::Behold { .. }
            | CostComponent::Blight(_)
            | CostComponent::Choose(_)
            | CostComponent::Unattach(_)
            | CostComponent::Reveal(_)) => (
                ActionSpaceKind::LookAndSelect,
                select(self.announced_cost_objects(player, payment, component)),
                source_focus(),
            ),
            CostComponent::BeholdChosenType { .. } => (
                ActionSpaceKind::Modal,
                (0..self.behold_type_option_count())
                    .map(|mode| Action::ChooseMode { player, mode })
                    .collect(),
                source_focus(),
            ),
            CostComponent::AnyOf(branches) => {
                let source = self.payment_source_object(&payment.operation);
                let frame = self.cost_frame(player, source);
                (
                    ActionSpaceKind::Modal,
                    branches
                        .iter()
                        .enumerate()
                        .filter(|(_, branch)| {
                            branch.iter().all(|cost| {
                                self.can_pay_component(
                                    player,
                                    source,
                                    &frame,
                                    cost,
                                    &payment.receipt,
                                )
                            })
                        })
                        .map(|(mode, _)| Action::ChooseMode { player, mode })
                        .collect(),
                    source_focus(),
                )
            }
            CostComponent::ExileFromHand { .. } => (
                ActionSpaceKind::LookAndSelect,
                select(self.exile_payment_objects(player, payment)),
                Vec::new(),
            ),
            CostComponent::ExileFromGraveyard { .. } => (
                ActionSpaceKind::LookAndSelect,
                select(self.graveyard_exile_objects(player, payment)),
                Vec::new(),
            ),
            component @ (CostComponent::ExileFromGraveyardSymbols { .. }
            | CostComponent::CollectEvidence { .. }
            | CostComponent::Craft { .. }
            | CostComponent::ExileFromGraveyardCardTypes { .. }) => {
                let mut actions = select(self.graveyard_exile_objects(player, payment));
                if component.check_graveyard_threshold().is_ok() {
                    actions.push(Action::PayCost { player });
                }
                (ActionSpaceKind::LookAndSelect, actions, Vec::new())
            }
            CostComponent::Forage { .. } => (
                ActionSpaceKind::LookAndSelect,
                select(self.forage_objects(player, payment)),
                Vec::new(),
            ),
            component @ (CostComponent::Sacrifice(..) | CostComponent::ReturnToHand(..)) => (
                ActionSpaceKind::LookAndSelect,
                select(self.announced_cost_objects(player, payment, component)),
                Vec::new(),
            ),
            CostComponent::Mana { .. } => {
                let actions = self.take_announced_mana_actions(player, payment);
                if payment.waterbends() {
                    (ActionSpaceKind::Waterbend, actions, source_focus())
                } else {
                    (ActionSpaceKind::PayOrNot, actions, Vec::new())
                }
            }
            // Each mode is a kind of counter on the creature chosen
            // (its `CounterKind` index), so the creature is the focus.
            CostComponent::RemoveCounters {
                choosing_from: Some(object),
                ..
            } => (
                ActionSpaceKind::Modal,
                self.announced_counter_choices(player, payment, *object)
                    .into_iter()
                    .map(|kind| Action::ChooseMode {
                        player,
                        mode: kind as usize,
                    })
                    .collect(),
                vec![self.state[*object].id],
            ),
            // The offers are about the permanent just tapped, so it is the
            // focus; each mode names its payment (`TapPayment::mode`).
            CostComponent::TapPays { tapped, options } => (
                ActionSpaceKind::Modal,
                options
                    .iter()
                    .map(|paid| Action::ChooseMode {
                        player,
                        mode: paid.mode(),
                    })
                    .collect(),
                vec![self.state[*tapped].id],
            ),
            CostComponent::Life(_)
            | CostComponent::LifeForMana(_)
            | CostComponent::OpponentGainsLife(_)
            | CostComponent::RemoveSourceCounters(..)
            | CostComponent::AddCounters(..)
            | CostComponent::RemovePlayerCounters(..)
            | CostComponent::GetCounters(..)
            | CostComponent::DiscardAtRandom
            | CostComponent::RevealChosen
            | CostComponent::DiscardHand
            | CostComponent::Loyalty(_)
            | CostComponent::Source(_)
            | CostComponent::Grantor(..)
            | CostComponent::SacrificePower { .. } => {
                unreachable!("paid as the payment completes, after its mana")
            }
        };
        ActionSpace {
            player: Some(player),
            kind,
            actions,
            focus,
        }
    }

    /// Narrow untrusted action ids at card-only entry points.
    fn chosen_card(&self, object: ObjectId) -> Result<CardId, AgentError> {
        self.state
            .card_of(object)
            .ok_or_else(|| AgentError("choice must name a card".into()))
    }

    pub(crate) fn execute_action(&mut self, action: &Action) -> Result<(), AgentError> {
        self.execute_action_with(action, Self::dispatch_action)
    }

    pub(super) fn execute_action_with(
        &mut self,
        action: &Action,
        dispatch: impl FnOnce(&mut Self, &Action) -> Result<(), AgentError>,
    ) -> Result<(), AgentError> {
        self.clear_staged_announced_actions();
        // What came before this action is a whole state (turn-based
        // actions, the last resolution); so is what the action leaves.
        self.presentation_cut();
        if self.state.opening().is_some() && self.state.suspended_decision.is_none() {
            self.choose_opening(action)?;
            self.presentation_cut();
            return Ok(());
        }
        dispatch(self, action)?;
        self.write_announced_choices()?;
        self.refresh_visible_cards();
        self.presentation_cut();
        Ok(())
    }

    fn dispatch_action(&mut self, action: &Action) -> Result<(), AgentError> {
        match action {
            Action::ChooseTrigger { player, trigger_id } => {
                self.choose_trigger(*player, *trigger_id)
            }
            Action::PlayLand { .. } if self.state.suspended_decision.is_some() => {
                self.execute_decision_action(action)
            }
            Action::PlayLand {
                profile,
                player,
                object,
                route,
            } => self.play_land(*player, self.chosen_card(*object)?, *route, *profile),
            Action::CastSpell { .. } if self.state.suspended_decision.is_some() => {
                self.execute_decision_action(action)
            }
            Action::CastSpell {
                player,
                object,
                route,
                profile,
                flash_cleanup_sacrifice,
            } => {
                self.cast_spell_action(*player, *object, *route, *profile, *flash_cleanup_sacrifice)
            }
            Action::ActivateAbility {
                player,
                permanent,
                ability_index,
            } => {
                if self.state.suspended_decision.is_some()
                    || matches!(self.paying(), Some((_, _, CostComponent::Mana { .. })))
                {
                    self.activate_mana_ability(*player, *permanent, *ability_index)
                } else {
                    self.activate_ability_action(*player, *permanent, *ability_index)
                }
            }
            Action::ActivateCardAbility {
                player,
                object,
                ability_index,
            } => {
                if self.state.suspended_decision.is_some()
                    || matches!(self.paying(), Some((_, _, CostComponent::Mana { .. })))
                {
                    self.activate_card_mana_ability(*player, *object, *ability_index)
                } else {
                    self.activate_card_ability_action(*player, *object, *ability_index)
                }
            }
            Action::TurnFaceUp { player, object } => {
                if self.state.zones.holder_in(*object, ZoneType::Command) == Some(*player) {
                    if self.state.priority.holder != *player
                        || !self.hidden_agenda(*object, *player)
                        || !self.state[*object].turn_face_up()
                    {
                        return Err(AgentError("cannot reveal this command object".into()));
                    }
                    // CR 116.2j, 702.106c. No stack object or priority pass.
                    self.state.invalidate_all();
                    self.emit(crate::flow::event::GameEvent::CardRevealed {
                        owner: *player,
                        definition: self.state[*object].definition_id,
                    });
                    self.state.priority_mut().on_non_pass_action();
                    return Ok(());
                }
                let permanent = self
                    .lookup_current_permanent(*object)
                    .map_err(|_| AgentError("face-down permanent has departed".into()))?;
                if self.state.priority.holder != *player
                    || self.state.permanents[permanent]
                        .as_ref()
                        .unwrap()
                        .controller
                        != *player
                {
                    return Err(AgentError("its controller must have priority".into()));
                }
                if self.has_restriction(permanent, crate::state::card::Restriction::CantTurnFaceUp)
                {
                    return Err(AgentError("it can't be turned face up".into()));
                }
                self.announce(super::knowledge::Announcement::TurnFaceUp, |game| {
                    if game.turn_up_mana_costs(*object).any(|cost| cost.x > 0) {
                        game.pending_choice = Some(PendingChoice::TurnFaceUpX {
                            player: *player,
                            object: *object,
                        });
                        Ok(())
                    } else {
                        game.pay_turn_up_cost(*player, *object, 0)
                    }
                })
            }
            Action::UnlockDoor { .. } | Action::LockDoor { .. }
                if self.state.suspended_decision.is_some() =>
            {
                self.execute_decision_action(action)
            }
            Action::LockDoor { .. } => {
                Err(AgentError("locking a door is not a special action".into()))
            }
            Action::UnlockDoor {
                player,
                object,
                door,
            } => {
                use super::decision::RootCompletion;
                if self.state.priority.holder != *player
                    || !self.can_cast_sorceries(*player)
                    || self
                        .lookup_current_permanent(*object)
                        .ok()
                        .and_then(|id| self.state.permanents[id].as_ref())
                        .is_none_or(|p| p.controller != *player)
                {
                    return Err(AgentError("cannot unlock a door now".into()));
                }
                let cost = self
                    .locked_door_cost(*object, *door)
                    .ok_or_else(|| AgentError("that door is not locked".into()))?;
                self.begin_special_action_payment(
                    *player,
                    *object,
                    CostComponent::mana(cost),
                    super::knowledge::Announcement::UnlockDoor,
                    RootCompletion::UnlockDoor {
                        object: *object,
                        door: *door,
                    },
                )
            }
            Action::TakeCompanion { player, object } => self.take_companion(*player, *object),
            Action::Plot {
                player,
                object,
                granted,
            } => self.plot(*player, *object, *granted),
            Action::Suspend { player, object } => self.suspend(*player, self.chosen_card(*object)?),
            Action::Foretell { player, object } => {
                if self.state.priority.holder != *player {
                    return Err(AgentError("player does not have priority".to_string()));
                }
                self.foretell(*player, self.chosen_card(*object)?)
            }
            Action::ChooseTarget { player, target } => {
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::ChooseTargets { .. } | PendingChoice::ActivatedTarget(_))
                ) {
                    self.announcement_target_action(*player, Some(*target))
                } else if self.placing_trigger().is_some() {
                    self.trigger_target_action(*player, Some(*target))
                } else if self.state.suspended_decision.is_some() {
                    self.execute_decision_action(action)
                } else {
                    Err(AgentError("no pending target choice".to_string()))
                }
            }
            Action::PassPriority { player } => {
                if self.state.priority.holder != *player {
                    return Err(AgentError("player does not have priority".to_string()));
                }
                self.presentation_passed(*player);
                self.pass_priority(*player);
                Ok(())
            }
            Action::DeclareAttacker {
                permanent,
                attack,
                exert,
                ..
            } => self.declare_attacker(*permanent, *attack, *exert),
            Action::DeclareBlocker {
                blocker, attacker, ..
            } => self.declare_blocker(*blocker, *attacker),
            Action::ChooseMode { player, mode }
                if self.state.suspended_decision.is_none()
                    && self.pending_choice.is_none()
                    && self
                        .state
                        .trigger_placement
                        .as_ref()
                        .is_some_and(|p| p.placing.is_some()) =>
            {
                self.choose_trigger_mode(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if self.state.suspended_decision.is_none()
                    && matches!(self.paying(), Some((_, _, CostComponent::Mana { .. }))) =>
            {
                self.announced_life_payment_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if self.state.suspended_decision.is_none()
                    && matches!(self.paying(), Some((_, _, CostComponent::TapPays { .. }))) =>
            {
                self.tap_pays_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if self.state.suspended_decision.is_none()
                    && matches!(
                        self.paying(),
                        Some((_, _, CostComponent::RemoveCounters { .. }))
                    ) =>
            {
                self.remove_counter_kind_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(
                    self.paying(),
                    Some((_, _, CostComponent::BeholdChosenType { .. }))
                ) && self.state.suspended_decision.is_none() =>
            {
                self.choose_behold_type(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(self.paying(), Some((_, _, CostComponent::AnyOf(_))))
                    && self.state.suspended_decision.is_none() =>
            {
                self.choose_announced_payment_branch(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::AnnounceHybrid { .. })
                ) =>
            {
                self.announce_hybrid_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::ActivationHybrid { .. })
                ) =>
            {
                self.announce_activation_hybrid_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::AdditionalCost { .. })
                ) =>
            {
                self.choose_spell_cost(*player, *mode)
            }
            Action::ChooseMode { .. } | Action::Decline { .. }
                if matches!(self.pending_choice, Some(PendingChoice::ActivationMode(_))) =>
            {
                self.activation_mode_action(action)
            }
            Action::ChooseMode { .. } | Action::Decline { .. }
                if matches!(self.pending_choice, Some(PendingChoice::SpellMode { .. })) =>
            {
                self.spell_mode_action(action)
            }
            Action::ChooseMode { player, mode }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::AnnounceAdditionalCount { .. })
                ) =>
            {
                self.announce_additional_count_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(self.pending_choice, Some(PendingChoice::AnnounceX { .. })) =>
            {
                self.announce_x_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(self.pending_choice, Some(PendingChoice::ActivationX { .. })) =>
            {
                self.choose_activation_x_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(self.pending_choice, Some(PendingChoice::TurnFaceUpX { .. })) =>
            {
                self.choose_turn_up_x_action(*player, *mode)
            }
            Action::ChooseMode { player, mode }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::DivideAmount { .. })
                ) =>
            {
                self.choose_division_amount(*player, *mode)
            }
            Action::SelectCard { player, object }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::ActivationUnattach { .. })
                ) =>
            {
                self.announce_activation_unattach_action(*player, *object)
            }
            Action::SelectCard { player, object }
                if matches!(self.pending_choice, Some(PendingChoice::Splice { .. })) =>
            {
                self.splice_action(*player, Some(*object))
            }
            Action::SelectCard { player, object }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::HarmonizeTap { .. })
                ) =>
            {
                self.harmonize_tap_action(*player, Some(*object))
            }
            Action::SelectCard { player, object }
                if matches!(
                    self.pending_choice,
                    Some(PendingChoice::EmergeSacrifice { .. })
                ) =>
            {
                self.emerge_sacrifice_action(*player, *object)
            }
            Action::SelectCard { player, object }
                if self.state.suspended_decision.is_none() && self.paying().is_some() =>
            {
                self.pay_with_object(*player, *object)
            }
            Action::ScryCard { .. }
            | Action::SelectCard { .. }
            | Action::ChooseMode { .. }
            | Action::LearnDiscard { .. }
            | Action::LearnTakeLesson { .. } => self.execute_decision_action(action),
            Action::Decline { player } => {
                if self.state.suspended_decision.is_some() {
                    return self.execute_decision_action(action);
                }
                match self.pending_choice {
                    Some(
                        PendingChoice::ActivatedTarget(_) | PendingChoice::ChooseTargets { .. },
                    ) => self.announcement_target_action(*player, None),
                    Some(PendingChoice::FreeCastChoice { .. }) => {
                        self.free_cast_choice_action(*player, false)
                    }
                    Some(PendingChoice::CastCostChoice { .. }) => {
                        self.cast_cost_choice_action(*player, false)
                    }
                    Some(PendingChoice::Splice { .. }) => self.splice_action(*player, None),
                    Some(PendingChoice::HarmonizeTap { .. }) => {
                        self.harmonize_tap_action(*player, None)
                    }
                    None if self.placing_trigger().is_some() => {
                        self.decline_trigger_target(*player)
                    }
                    _ => Err(AgentError("nothing to decline".to_string())),
                }
            }
            Action::PayCost { player } => {
                if self.state.suspended_decision.is_some() {
                    return self.execute_decision_action(action);
                }
                match self.pending_choice {
                    Some(PendingChoice::FreeCastChoice { .. }) => {
                        self.free_cast_choice_action(*player, true)
                    }
                    Some(PendingChoice::CastCostChoice { .. }) => {
                        self.cast_cost_choice_action(*player, true)
                    }
                    Some(PendingChoice::Pay { .. }) => self.pay_cost_action(*player),
                    _ => Err(AgentError("no cost payment is pending".to_string())),
                }
            }
            Action::WaterbendTap { player, permanent } => {
                if self.state.suspended_decision.is_some() {
                    return self.execute_decision_action(action);
                }
                self.help_tap_action(*player, *permanent)
            }
            Action::PayLifeToAddMana { player } => {
                self.pay_life_to_add_mana(*player)?;
                self.resume_after_mana_production(*player)
            }
            Action::TapForMana { player, permanent } => {
                self.tap_for_mana_action(*player, *permanent)
            }
        }
    }
}

/// Announcing X offers each payable value as a `ChooseMode` whose mode is X.
fn x_action_space(
    player: PlayerId,
    values: impl IntoIterator<Item = i32>,
    focus: Vec<PublicId>,
) -> ActionSpace {
    ActionSpace {
        player: Some(player),
        kind: ActionSpaceKind::Modal,
        actions: values
            .into_iter()
            .map(|x| Action::ChooseMode {
                player,
                mode: x as usize,
            })
            .collect(),
        focus,
    }
}

/// What a direct tap pays, as "{W} or {1} (convoke)", or "{1} (convoke)
/// or {1} (waterbend)" when its reasons differ.
fn tap_payments_text(options: &[TapPayment]) -> String {
    let mut text = String::new();
    for (index, paid) in options.iter().enumerate() {
        if index > 0 {
            text.push_str(" or ");
        }
        text.push_str(&paid.pip.symbol());
        if options
            .get(index + 1)
            .is_none_or(|next| next.toward != paid.toward)
        {
            text.push_str(&format!(" ({})", toward_keyword(paid.toward)));
        }
    }
    text
}

/// The keyword a direct tap pays by.
fn toward_keyword(toward: Toward) -> &'static str {
    match toward {
        Toward::Convoke => "convoke",
        Toward::Improvise => "improvise",
        Toward::TapCreatureForMana => "tap for mana",
        _ => "waterbend",
    }
}

/// The word a `ChooseObject` action starts with: what the instruction does
/// to the chosen permanent.
fn choice_verb(effect: &Effect) -> &'static str {
    match effect {
        Effect::Sacrifice { .. } => "Sacrifice",
        Effect::Prepare { .. } => "Prepare",
        Effect::Unprepare { .. } => "Unprepare",
        Effect::LinkExiled { .. } => "Link exiled cards",
        Effect::RingTemptsYou => "RingTemptsYou",
        Effect::ChooseRingBearer { .. } => "ChooseRingBearer",
        Effect::Harness { .. } => "Harness",
        Effect::Solve { .. } => "Solve",
        Effect::UnlockDoor { .. } => "UnlockDoor",
        Effect::TurnFaceUp { .. } => "TurnFaceUp",
        Effect::Suspect { .. } => "Suspect",
        Effect::Unsuspect { .. } => "Unsuspect",
        Effect::Monstrosity { .. } => "Monstrosity",
        Effect::Connive { .. } => "Connive",
        Effect::Explore { .. } => "Explore",
        Effect::Tap { .. } => "Tap",
        Effect::Enlist => "Enlist",
        Effect::Untap { .. } => "Untap",
        Effect::Unattach { .. } => "Unattach",
        Effect::Destroy { .. } => "Destroy",
        Effect::Move {
            to: ZoneType::Exile,
            ..
        } => "Exile",
        Effect::Move {
            to: ZoneType::Hand, ..
        } => "Return",
        _ => "Choose",
    }
}

/// A face-down spell shows no name, so its offer names the card its caster
/// is casting.
fn face_down_label(card: &PrintedCharacteristics) -> String {
    format!("Cast {} face down for {{3}}", card.name)
}

/// A cast with changed text keeps the card's name (CR 702.96a, 702.148a), so
/// its offer names the cost that selects that text.
fn spell_profile_label(profile: SpellProfile, face: &PrintedCharacteristics) -> String {
    if profile == SpellProfile::SplitFused {
        return " (fused)".into();
    }
    if profile == SpellProfile::Prototype {
        if let Some(cost) = &face.mana_cost {
            return format!(" (prototype {})", cost_description(cost));
        }
    }
    if let SpellProfile::Swapped(keyword) = profile {
        if let Some(cost) = face.text_swap_alternative(keyword) {
            return format!(
                " for its {} cost {}",
                keyword.word(),
                match cost {
                    AlternativeCost::Bestow(payment) => payment_description(payment),
                    _ => cost_description(&cost.mana()),
                }
            );
        }
    }
    String::new()
}

#[cfg(test)]
mod identity_tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{flow::turn::PhaseKind, search_state::witness, state::player::PlayerConfig};

    #[test]
    fn priority_skips_only_a_forced_pass_after_float_filtering() {
        use crate::state::ability::{TriggerCondition, TriggerSubject, TriggeredAbility};

        let deck = BTreeMap::from([("Mountain".into(), 40)]);
        let mut root = Game::new(
            vec![
                PlayerConfig::new("a", deck.clone()),
                PlayerConfig::new("b", deck),
            ],
            490,
            false,
        );
        root.keep_opening_hands();
        let player = root.active_player();
        let opponent = root.next_player(player);
        let land = root
            .scenario_force_battlefield(opponent, "Mountain", true)
            .unwrap();
        let object = root.permanent_object(land).unwrap();
        for (mode, triggered, visible) in [
            (ManaFloats::Off, false, false),
            (ManaFloats::All, false, true),
            (ManaFloats::Usable, false, false),
            (ManaFloats::Usable, true, true),
        ] {
            let mut manual = root.clone();
            manual.mana_floats[opponent.0] = mode;
            if triggered {
                manual.state[object].abilities.push(TriggeredAbility {
                    condition: TriggerCondition::TappedForMana {
                        subject: TriggerSubject::This,
                    },
                    intervening_if: None,
                    program: vec![Effect::gain_life(1)].into(),
                });
            }
            let mut automatic = manual.clone();
            automatic.skip_trivial = true;
            let skipped = automatic.skipped_priority_passes;
            manual.step(0).unwrap();
            automatic.step(0).unwrap();
            let space = manual.action_space().unwrap();
            assert_eq!(space.player, Some(opponent));
            assert_eq!(space.actions[0], Action::PassPriority { player: opponent });
            if visible {
                assert!(matches!(
                    space.actions.as_slice(),
                    [_, Action::TapForMana { .. }]
                ));
            } else {
                assert_eq!(space.actions.len(), 1);
                manual.step(0).unwrap();
            }
            assert_eq!(
                automatic.skipped_priority_passes - skipped,
                usize::from(!visible)
            );
            assert_eq!(automatic.action_space(), manual.action_space());
            assert_eq!(
                automatic.state.deterministic_hash_value(),
                manual.state.deterministic_hash_value()
            );
        }
    }

    #[test]
    fn priority_keeps_pass_between_activations_and_floats() {
        use crate::state::card::ActivatedAbilityDefinition;

        let deck = BTreeMap::from([("Mountain".into(), 32), ("Sol Ring".into(), 8)]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck.clone()),
                PlayerConfig::new("b", deck),
            ],
            490,
            true,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.scenario_clear_hand(player);
        game.scenario_force_card_in_hand(player, "Sol Ring")
            .unwrap();
        let hand = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        game.state[hand].activated_abilities = vec![ActivatedAbilityDefinition {
            zone: ActivationZone::Hand,
            ..Default::default()
        }];
        let land = game
            .scenario_force_battlefield(player, "Mountain", true)
            .unwrap();
        let object = game.permanent_object(land).unwrap();
        game.state[object].activated_abilities = vec![ActivatedAbilityDefinition::default()];
        game.mana_floats[player.0] = ManaFloats::Usable;

        let actions = game.priority_actions(player, true);
        assert_eq!(actions, game.priority_action_space(player).actions);
        assert!(
            matches!(
                actions.as_slice(),
                [
                    Action::CastSpell { .. },
                    Action::ActivateAbility { .. },
                    Action::ActivateCardAbility { .. },
                    Action::PassPriority { .. },
                    Action::TapForMana { .. },
                ]
            ),
            "{actions:?}"
        );
    }

    #[test]
    fn phyrexian_revoker_checks_hand_abilities_at_offer_and_execution() {
        use crate::state::{
            card::{ActivatedAbilityDefinition, Restriction, StaticAbility},
            mana::Mana,
            payment::How,
            permanent::ValueChoice,
        };
        for (source, mana, nonmana) in [
            ("Phyrexian Revoker", false, false),
            ("Sorcerous Spyglass", true, false),
            ("Clarion Conqueror", true, true),
        ] {
            let deck = BTreeMap::from([("Sol Ring".into(), 32), (source.into(), 8)]);
            let (mut game, player, hand) =
                priority_hand(deck, "Sol Ring", PhaseKind::PrecombatMain);
            game.mana_floats[player.0] = crate::state::player::ManaFloats::All;
            let lock = game
                .scenario_force_battlefield(player, source, true)
                .unwrap();
            if source != "Clarion Conqueror" {
                game.state.permanents[lock].as_mut().unwrap().chosen =
                    Some(ValueChoice::CardName("Sol Ring".into()).into());
            }
            game.state[hand].activated_abilities = vec![
                ActivatedAbilityDefinition {
                    zone: ActivationZone::Hand,
                    costs: vec![PaymentCost::source(How::Exiled)],
                    effects: vec![Effect::add_mana(Mana::parse("R"))].into(),
                    ..Default::default()
                },
                ActivatedAbilityDefinition {
                    zone: ActivationZone::Hand,
                    costs: vec![PaymentCost::source(How::Discarded)],
                    cycling: true,
                    effects: vec![Effect::draw_cards(1.into())].into(),
                    ..Default::default()
                },
            ];
            let check = |game: &Game, index, allowed: bool| {
                let action = Action::ActivateCardAbility {
                    player,
                    object: hand,
                    ability_index: index,
                };
                assert_eq!(
                    game.priority_actions(player, true).contains(&action),
                    allowed,
                    "{source} {index}"
                );
                let card = game.state.card_of(hand).unwrap();
                assert_eq!(
                    game.card_ability_in_zone(player, card, index).is_some(),
                    allowed
                );
                let mut branch = game.clone();
                let result = branch.activate_card_ability_action(player, hand, index);
                assert_eq!(result.is_ok(), allowed, "{source} {index} {result:?}");
                assert_eq!(
                    branch.state.zones.zone_of(branch.state.object_of(card)),
                    Some(if !allowed {
                        ZoneType::Hand
                    } else if index == 0 {
                        ZoneType::Exile
                    } else {
                        ZoneType::Graveyard
                    })
                );
            };
            check(&game, 0, mana);
            check(&game, 1, nonmana);
            let object = game.permanent_object(lock).unwrap();
            if source == "Clarion Conqueror" {
                let StaticAbility::Restriction(rule) = &mut game.state[object].statics[0] else {
                    unreachable!()
                };
                rule.kind = Restriction::CantActivateNonmanaAbilities;
                check(&game, 1, true);
            }
            game.move_object(object, ZoneType::Graveyard);
            check(&game, 0, true);
            check(&game, 1, true);
        }
    }

    fn priority_hand(
        deck: BTreeMap<String, usize>,
        card: &str,
        phase: PhaseKind,
    ) -> (Game, PlayerId, ObjectId) {
        let mut game = Game::new(
            vec![
                PlayerConfig::new("a", deck.clone()),
                PlayerConfig::new("b", deck),
            ],
            490,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = phase as usize;
        game.state.turn.current_step = 0;
        game.scenario_clear_hand(player);
        game.scenario_force_card_in_hand(player, card).unwrap();
        let object = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        (game, player, object)
    }

    #[test]
    fn room_door_discount_tracks_each_board_until_payment_begins() {
        use crate::state::mana::Mana;
        let room = "Unholy Annex // Ritual Chamber";
        let glimmer = "Inquisitive Glimmer";
        let deck = BTreeMap::from([(room.into(), 20), (glimmer.into(), 20)]);
        let (mut game, player, card) = priority_hand(deck, room, PhaseKind::PrecombatMain);
        game.move_object(card, ZoneType::Battlefield);
        let id = game
            .scenario_force_battlefield(player, glimmer, false)
            .unwrap();
        let source = game.permanent_object(id).unwrap();
        let labels = |game: &mut Game, pool: &str| {
            *game.state.mana_pool_mut(player) = Mana::parse(pool).into();
            game.scenario_refresh_priority().unwrap();
            game.semantic_decision_frame()
                .unwrap()
                .offers
                .into_iter()
                .map(|offer| offer.label)
                .filter(|label| label.starts_with("Unlock "))
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&mut game, "1B"), ["Unlock Unholy Annex for {1}{B}"]);
        let mut branch = game.fork_observed();
        branch.move_object(source, ZoneType::Graveyard);
        assert!(labels(&mut branch, "1B").is_empty());
        assert_eq!(
            labels(&mut branch, "2B"),
            ["Unlock Unholy Annex for {2}{B}"]
        );

        assert_eq!(labels(&mut game, "1BR"), ["Unlock Unholy Annex for {1}{B}"]);
        let slot = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(|a| matches!(a, Action::UnlockDoor { .. }))
            .unwrap();
        game.step(slot).unwrap();
        game.move_object(source, ZoneType::Graveyard);
        let Decision::Payment(payment) = &game.state.suspended_decision.as_ref().unwrap().decision
        else {
            panic!("expected a choice of mana to spend");
        };
        assert_eq!(
            payment.owed,
            [CostComponent::mana(ManaCost {
                purpose: SpendingContext::UnlockDoor,
                ..ManaCost::parse("1B")
            })]
        );
    }

    #[test]
    fn priority_offers_foretell_before_plot_and_outside_sorcery_timing() {
        use crate::state::mana::Mana;

        let deck = BTreeMap::from([("Sol Ring".into(), 40)]);
        let (mut game, player, object) = priority_hand(deck, "Sol Ring", PhaseKind::PrecombatMain);
        *game.state.mana_pool_mut(player) = Mana::parse("2").into();
        game.state[object].statics.extend([
            StaticAbility::Plot(ManaCost::parse("1")),
            StaticAbility::Foretell(ManaCost::parse("1")),
        ]);
        let special = |game: &Game| {
            game.priority_actions(player, false)
                .into_iter()
                .filter(|a| matches!(a, Action::Plot { .. } | Action::Foretell { .. }))
                .collect::<Vec<_>>()
        };
        let foretell = Action::Foretell { player, object };
        assert_eq!(
            special(&game),
            [
                foretell.clone(),
                Action::Plot {
                    player,
                    object,
                    granted: false
                }
            ]
        );
        game.state.turn.current_phase = PhaseKind::Ending as usize;
        assert_eq!(special(&game), [foretell]);
    }

    #[test]
    fn printed_plot_requires_a_live_zone_permission() {
        let deck = BTreeMap::from([("Slickshot Show-Off".into(), 40)]);
        let (mut game, player, object) =
            priority_hand(deck, "Slickshot Show-Off", PhaseKind::PrecombatMain);
        assert!(game.plot_cost(player, object, false).is_some());
        assert_eq!(game.plot_cost(player, object, true), None);

        game.scenario_clear_hand(player);
        assert!(game.state[object].plot().is_some());
        assert_eq!(game.plot_cost(player, object, false), None);
        assert_eq!(game.plot_cost(player, object, true), None);
    }

    #[test]
    fn priority_tracks_next_creature_flash_on_a_plain_hand_cast() {
        use crate::state::{
            card::CardType,
            effect::{Affected, EffectDuration, Modification},
            mana::Mana,
        };
        let deck = BTreeMap::from([("Llanowar Elves".into(), 40)]);
        let (mut game, player, object) = priority_hand(deck, "Llanowar Elves", PhaseKind::Ending);
        *game.state.mana_pool_mut(player) = Mana::parse("G").into();
        let offered = |game: &Game| {
            game.compute_player_actions(player).into_iter().any(
                |action| matches!(action, Action::CastSpell { object: id, .. } if id == object),
            )
        };
        assert!(!offered(&game));
        for target in [
            Affected::Player(player),
            Affected::NextSpellOfType(player, CardType::Creature),
        ] {
            game.apply_continuous(
                None,
                player,
                [target],
                Modification::NextCreatureCastFlash,
                EffectDuration::EndOfTurn,
            );
            assert!(offered(&game));
            game.end_next_creature_cast_flash(player, false);
            assert!(!offered(&game));
        }
    }

    #[test]
    fn priority_offers_split_halves_in_order_without_a_front_cast() {
        use crate::state::{card::InsetSpell, mana::Mana};
        let deck = BTreeMap::from([("Opt".into(), 40)]);
        let (mut game, player, object) = priority_hand(deck, "Opt", PhaseKind::Ending);
        let half = game.state[object].retained_base().1.clone();
        game.state[object].inset = Some(InsetSpell::Split {
            left: half.clone().into(),
            right: half.into(),
        });
        *game.state.mana_pool_mut(player) = Mana::parse("U").into();
        let profiles = game
            .compute_player_actions(player)
            .into_iter()
            .filter_map(|action| match action {
                Action::CastSpell { profile, .. } => Some(profile),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            profiles,
            [SpellProfile::SplitLeft, SpellProfile::SplitRight]
        );
    }

    #[test]
    fn priority_keeps_hand_timing_costs_and_cleanup_choices() {
        use crate::state::{
            ability::{Condition, ObjectSelector},
            card::Keyword,
            mana::Mana,
        };
        let deck = BTreeMap::from([("Sol Ring".into(), 40)]);
        let (mut game, player, object) = priority_hand(deck, "Sol Ring", PhaseKind::Ending);
        let casts = |game: &Game| {
            game.compute_player_actions(player)
                .into_iter()
                .filter_map(|action| match action {
                    Action::CastSpell {
                        flash_cleanup_sacrifice,
                        ..
                    } => Some(flash_cleanup_sacrifice),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        *game.state.mana_pool_mut(player) = Mana::parse("1").into();
        assert!(casts(&game).is_empty());
        let mut taxed = game.clone();
        taxed.state[object]
            .additional_costs
            .push(AdditionalCost::FlashSurcharge(PaymentCost::Mana(
                ManaCost::parse("1"),
            )));
        assert!(casts(&taxed).is_empty());
        *taxed.state.mana_pool_mut(player) = Mana::parse("2").into();
        assert_eq!(casts(&taxed), [false]);

        game.state[object]
            .statics
            .push(StaticAbility::FlashWithCleanupSacrifice);
        assert_eq!(casts(&game), [true]);
        game.state[object].keywords.insert(Keyword::Flash);
        assert_eq!(casts(&game), [false, true]);

        *taxed.state.mana_pool_mut(player) = Mana::parse("1").into();
        taxed.state[object]
            .statics
            .push(StaticAbility::FlashIf(Condition::at_least(
                ObjectSelector::Zone(ZoneType::Graveyard).count(),
                1,
            )));
        assert!(casts(&taxed).is_empty());
        let top = taxed.state.zones.zone_objects(ZoneType::Library, player)[0];
        taxed.move_object(top, ZoneType::Graveyard);
        assert_eq!(casts(&taxed), [false]);
    }

    #[test]
    fn priority_keeps_a_cards_own_flash_permission_in_exile() {
        use crate::state::{
            mana::Mana,
            permission::{PlayTerms, StaticPlay},
        };
        let deck = BTreeMap::from([("Sol Ring".into(), 40)]);
        let (mut game, player, hand) = priority_hand(deck, "Sol Ring", PhaseKind::Ending);
        let object = game.move_object(hand, ZoneType::Exile);
        *game.state.mana_pool_mut(player) = Mana::parse("1").into();
        game.state[object]
            .statics
            .push(StaticAbility::PlayPermission(
                StaticPlay::new(
                    PlayScope::ThisCard(ZoneType::Exile),
                    PlayTerms {
                        flash: true,
                        ..Default::default()
                    },
                )
                .into(),
            ));
        let actions = game.compute_player_actions(player);
        assert_eq!(
            game.resolved_play_route(&actions[0]),
            Some(PlayRoute::SelfCard(0))
        );
        // A grant on the same appearance adds one route, not a second
        // visit to both routes.
        let mut fork = game.fork_unobserved();
        fork.state.cast_permissions.grant(PlayGrant::new(
            object,
            player,
            crate::state::permission::PlayDuration::ThisTurn,
            PlayTerms {
                flash: true,
                cost: PlayCost::WithoutPayingManaCost,
                ..Default::default()
            },
        ));
        let routes = fork
            .compute_player_actions(player)
            .iter()
            .filter_map(|a| fork.resolved_play_route(a))
            .collect::<Vec<_>>();
        assert_eq!(routes, [PlayRoute::Grant(0), PlayRoute::SelfCard(0)]);
        game.execute_action(&actions[0]).unwrap();
    }

    #[test]
    fn priority_granted_sneak_opens_only_for_an_unblocked_attacker() {
        use crate::{
            flow::combat::{AttackTarget, CombatState},
            state::{
                mana::Mana,
                permission::{PlayDuration, PlayTerms},
            },
        };
        let deck = BTreeMap::from([("Gray Ogre".into(), 40)]);
        let (mut game, player, hand) = priority_hand(deck, "Gray Ogre", PhaseKind::Combat);
        game.state.turn.current_step = 2; // Declare blockers
        let object = game.move_object(hand, ZoneType::Graveyard);
        let mut grant = PlayGrant::new(
            object,
            player,
            PlayDuration::ThisTurn,
            PlayTerms {
                cost: PlayCost::Sneak(Some(ManaCost::parse("B"))),
                ..Default::default()
            },
        );
        grant.keyword = Some(PlayKeyword::Sneak);
        game.state.cast_permissions.grant(grant);
        *game.state.mana_pool_mut(player) = Mana::parse("B").into();
        let cast = Action::CastSpell {
            player,
            object,
            profile: SpellProfile::Front,
            route: None,
            flash_cleanup_sacrifice: false,
        };
        assert!(!game.compute_player_actions(player).contains(&cast));
        let attacker = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        game.state.combat = Some(Box::new(CombatState {
            attack_targets: vec![(
                attacker,
                Some(AttackTarget::Player(game.next_player(player))),
            )],
            ..Default::default()
        }));
        assert!(game.compute_player_actions(player).contains(&cast));
        game.execute_action(&cast).unwrap();
    }

    #[test]
    fn priority_names_overlapping_hand_routes_before_checking_payment() {
        use crate::state::mana::Mana;

        let deck = BTreeMap::from([
            ("Island".into(), 30),
            ("Tidal Errand".into(), 5),
            ("Omniscience".into(), 5),
        ]);
        let (mut game, player, object) =
            priority_hand(deck, "Tidal Errand", PhaseKind::PrecombatMain);
        let cast = |route| Action::CastSpell {
            player,
            object,
            profile: SpellProfile::Front,
            route,
            flash_cleanup_sacrifice: false,
        };
        // CR 712.8b, 712.9. Only the spell face gains a second route.
        let land = Action::PlayLand {
            player,
            object,
            profile: SpellProfile::BackFace,
            route: None,
        };
        let actions = |game: &Game| game.compute_player_actions(player);
        let pass = Action::PassPriority { player };
        *game.state.mana_pool_mut(player) = Mana::parse("1U").into();
        assert_eq!(actions(&game), [cast(None), land.clone(), pass.clone()]);

        let source = game
            .scenario_force_battlefield(player, "Omniscience", true)
            .unwrap();
        let permanent = game.live_permanent(source);
        let free = cast(Some(PlayRoute::Static {
            source: permanent.object,
            permanent_id: permanent.id,
            slot: 0,
            kind: None,
        }));
        assert_eq!(
            actions(&game),
            [
                cast(Some(PlayRoute::Hand)),
                free.clone(),
                land.clone(),
                pass.clone(),
            ]
        );
        *game.state.mana_pool_mut(player) = Mana::default().into();
        assert_eq!(actions(&game), [free, land, pass]);
    }

    #[test]
    fn priority_play_grants_share_terms_but_keep_distinct_land_plays() {
        use crate::{flow::decision::Frame, state::permission::PlayDuration};
        use std::sync::Arc;
        let deck = BTreeMap::from([("Island".into(), 40)]);
        let (mut game, player, hand) = priority_hand(deck, "Island", PhaseKind::PrecombatMain);
        // Exceed the inline capacity and keep every appearance in issue order.
        game.run_execution(Frame::new(
            player,
            Effect::exile_top_to_play(17, PlayDuration::ThisTurn),
        ))
        .unwrap();
        let grants = &game.state.cast_permissions.grants;
        assert_eq!(grants.len(), 17);
        let mut fork = game.fork_unobserved();
        let shared = &fork.state.cast_permissions.grants[0].terms;
        assert!(grants.iter().all(|grant| Arc::ptr_eq(&grant.terms, shared)));
        let land = |object| Action::PlayLand {
            player,
            object,
            profile: SpellProfile::Front,
            route: None,
        };
        let mut actions = vec![land(hand)];
        actions.extend(grants.iter().map(|grant| land(grant.object)));
        actions.push(Action::PassPriority { player });
        assert_eq!(game.compute_player_actions(player), actions);
        fork.execute_action(&actions[1]).unwrap();
        assert_eq!(
            fork.compute_player_actions(player),
            [Action::PassPriority { player }]
        );
        assert_eq!(game.compute_player_actions(player), actions);
    }

    #[test]
    fn priority_groups_interleaved_grants_by_live_appearance_in_issue_order() {
        use crate::state::permission::{PlayDuration, PlayTerms};

        let deck = BTreeMap::from([("Island".into(), 150)]);
        let (mut game, player, hand) = priority_hand(deck, "Island", PhaseKind::PrecombatMain);
        let outside = [player, game.next_player(player)]
            .into_iter()
            .flat_map(|owner| {
                game.state
                    .zones
                    .zone_objects(ZoneType::Library, owner)
                    .iter()
                    .copied()
            })
            .find(|id| id.slot() >= 256)
            .unwrap();
        let high = game.move_object(outside, ZoneType::Exile);
        let old = game.move_object(hand, ZoneType::Exile);
        let grave = game.move_object(old, ZoneType::Graveyard);
        let low = game
            .state
            .zones
            .zone_objects(ZoneType::Library, player)
            .iter()
            .copied()
            .find(|id| id.slot() < 256)
            .unwrap();
        let low = game.move_object(low, ZoneType::Exile);
        for (object, flash) in [
            (old, false),
            (high, false),
            (low, false),
            (grave, true),
            (high, true),
            (low, true),
        ] {
            game.state.cast_permissions.grant(PlayGrant::new(
                object,
                player,
                PlayDuration::ThisTurn,
                PlayTerms {
                    play_lands: true,
                    flash,
                    ..Default::default()
                },
            ));
        }
        let land = |object, key: Option<usize>| Action::PlayLand {
            player,
            object,
            profile: SpellProfile::Front,
            route: key.map(PlayRoute::Grant),
        };
        assert_eq!(
            game.compute_player_actions(player),
            [
                land(grave, None),
                land(high, Some(0)),
                land(high, Some(1)),
                land(low, Some(0)),
                land(low, Some(1)),
                Action::PassPriority { player },
            ]
        );
        game.state.turn.current_phase = PhaseKind::Ending as usize;
        assert_eq!(
            game.compute_player_actions(player),
            [
                land(grave, None),
                land(high, Some(1)),
                land(low, Some(1)),
                Action::PassPriority { player },
            ]
        );
    }

    #[test]
    fn play_land_spends_only_the_land_face_of_overlapping_grants() {
        use crate::{
            flow::cast_permission::PlayGrant,
            state::{
                effect::{Affected, EffectDuration, Modification},
                mana::Mana,
                permission::{PlayDuration, PlayTerms},
            },
        };
        let deck = BTreeMap::from([("Island".into(), 30), ("Kelp Hollow".into(), 10)]);
        let (mut game, player, card) = priority_hand(deck, "Kelp Hollow", PhaseKind::PrecombatMain);
        let object = game.move_object(card, ZoneType::Exile);
        for flash in [false, true] {
            game.state.cast_permissions.grant(PlayGrant::new(
                object,
                player,
                PlayDuration::ThisTurn,
                PlayTerms {
                    play_lands: true,
                    flash,
                    ..Default::default()
                },
            ));
        }
        *game.state.mana_pool_mut(player) = Mana::parse("2U").into();
        let land = |key| Action::PlayLand {
            player,
            object,
            profile: SpellProfile::Front,
            route: Some(PlayRoute::Grant(key)),
        };
        let spell = |key| Action::CastSpell {
            player,
            object,
            profile: SpellProfile::BackFace,
            route: Some(PlayRoute::Grant(key)),
            flash_cleanup_sacrifice: false,
        };
        for play in 0..2 {
            if play == 1 {
                game.apply_continuous(
                    None,
                    player,
                    [Affected::Player(player)],
                    Modification::AdditionalLandPlay,
                    EffectDuration::EndOfTurn,
                );
            }
            game.scenario_force_card_in_hand(player, "Island").unwrap();
            let island = Action::PlayLand {
                player,
                object: game.state.zones.zone_objects(ZoneType::Hand, player)[0],
                profile: SpellProfile::Front,
                route: None,
            };
            assert_eq!(
                game.compute_player_actions(player),
                [
                    island.clone(),
                    land(0),
                    land(1),
                    spell(0),
                    spell(1),
                    Action::PassPriority { player }
                ]
            );
            game.execute_action(&island).unwrap();
            assert_eq!(
                game.compute_player_actions(player),
                [spell(0), spell(1), Action::PassPriority { player }]
            );
        }
    }

    #[test]
    fn priority_follows_card_activations_into_previously_inert_zones() {
        use crate::state::card::ActivatedAbilityDefinition;

        let deck = BTreeMap::from([("Mountain".into(), 40)]);
        let (mut game, player, mut object) =
            priority_hand(deck, "Mountain", PhaseKind::PrecombatMain);
        game.state[object].activated_abilities = [ActivationZone::Graveyard, ActivationZone::Exile]
            .map(|zone| ActivatedAbilityDefinition {
                zone,
                ..Default::default()
            })
            .into();

        let actions = |game: &Game| game.compute_player_actions(player);
        assert!(matches!(
            actions(&game).as_slice(),
            [Action::PlayLand { .. }, Action::PassPriority { .. }]
        ));
        for (ability_index, zone) in [ZoneType::Graveyard, ZoneType::Exile]
            .into_iter()
            .enumerate()
        {
            object = game.move_object(object, zone);
            assert_eq!(
                actions(&game),
                [
                    Action::ActivateCardAbility {
                        player,
                        object,
                        ability_index,
                    },
                    Action::PassPriority { player },
                ]
            );
        }
        game.state[object].activated_abilities.clear();
        assert_eq!(actions(&game), [Action::PassPriority { player }]);
        game.state[object]
            .activated_abilities
            .push(ActivatedAbilityDefinition {
                zone: ActivationZone::Exile,
                ..Default::default()
            });
        assert!(matches!(
            actions(&game)[0],
            Action::ActivateCardAbility { .. }
        ));
    }

    #[test]
    fn priority_preserves_graveyard_routes_and_card_activation_order() {
        use crate::{
            flow::cast_permission::PlayGrant,
            state::{
                card::{ActivatedAbilityDefinition, StaticAbility},
                permission::{PlayDuration, PlayTerms, StaticPlay},
            },
        };
        let deck = BTreeMap::from([("Mountain".into(), 40)]);
        let (mut game, player, hand) = priority_hand(deck, "Mountain", PhaseKind::PrecombatMain);
        let [self_play, granted, dead] = [(); 3].map(|()| {
            let object = game.state.zones.zone_objects(ZoneType::Library, player)[0];
            game.move_object(object, ZoneType::Graveyard)
        });
        let terms = PlayTerms {
            play_lands: true,
            ..Default::default()
        };
        game.state[self_play].statics = vec![StaticAbility::PlayPermission(
            StaticPlay::new(PlayScope::ThisCard(ZoneType::Graveyard), terms.clone()).into(),
        )];
        for (object, zone) in [
            (hand, ActivationZone::Hand),
            (granted, ActivationZone::Graveyard),
            (dead, ActivationZone::Hand),
        ] {
            game.state[object].activated_abilities = vec![ActivatedAbilityDefinition {
                zone,
                ..Default::default()
            }];
        }

        let play = |object| Action::PlayLand {
            player,
            object,
            profile: SpellProfile::Front,
            route: None,
        };
        let activate = |object| Action::ActivateCardAbility {
            player,
            object,
            ability_index: 0,
        };
        let actions = |game: &Game| game.compute_player_actions(player);
        assert_eq!(
            actions(&game),
            [
                play(hand),
                play(self_play),
                activate(hand),
                activate(granted),
                Action::PassPriority { player }
            ]
        );
        game.state.cast_permissions.grant(PlayGrant::new(
            granted,
            player,
            PlayDuration::ThisTurn,
            terms,
        ));
        assert_eq!(
            actions(&game),
            [
                play(hand),
                play(self_play),
                play(granted),
                activate(hand),
                activate(granted),
                Action::PassPriority { player }
            ]
        );
    }

    #[test]
    fn stale_card_action_cannot_follow_a_card_back_to_hand() {
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", BTreeMap::from([("Mountain".into(), 40)])),
                PlayerConfig::new("p1", BTreeMap::from([("Island".into(), 40)])),
            ],
            400_715,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = 1;
        game.state.turn.current_step = 0;
        let old = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let card = game.state.card_of(old).unwrap();
        let exiled = game.move_object(old, ZoneType::Exile);
        let returned = game.move_object(exiled, ZoneType::Hand);
        let before = witness(&game);
        assert!(game
            .execute_action(&Action::PlayLand {
                player,
                object: old,
                route: None,
                profile: crate::state::card::SpellProfile::Front,
            })
            .is_err());
        assert_eq!(witness(&game), before);
        assert_eq!(game.chosen_card(returned).unwrap(), card);
        assert!(game
            .execute_action(&Action::PlayLand {
                player,
                object: returned,
                route: None,
                profile: crate::state::card::SpellProfile::Front,
            })
            .is_ok());
        assert_eq!(
            game.state.zones.zone_of(game.state.object_of(card)),
            Some(ZoneType::Battlefield)
        );
    }

    /// A land play, like a cast, needs priority and no pending choice.
    #[test]
    fn play_land_requires_priority_and_no_pending_choice() {
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", BTreeMap::from([("Mountain".into(), 40)])),
                PlayerConfig::new("p1", BTreeMap::from([("Island".into(), 40)])),
            ],
            3_051,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = 1;
        game.state.turn.current_step = 0;
        let land = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let play = Action::PlayLand {
            player,
            object: land,
            route: None,
            profile: crate::state::card::SpellProfile::Front,
        };
        let before = witness(&game);
        game.state.priority.holder = PlayerId(1 - player.0);
        assert!(game.execute_action(&play).is_err());
        game.state.priority.holder = player;
        game.pending_choice = Some(PendingChoice::AnnounceX {
            player,
            object: land,
            cast: Default::default(),
        });
        assert!(game.execute_action(&play).is_err());
        game.pending_choice = None;
        assert_eq!(witness(&game), before);
        assert!(game.execute_action(&play).is_ok());
    }

    #[test]
    fn play_land_at_instant_timing_with_printed_or_granted_flash() {
        use crate::{
            flow::cast_permission::PlayGrant,
            state::{
                card::Keyword,
                permission::{PlayDuration, PlayTerms},
            },
        };

        let deck = BTreeMap::from([("Mountain".into(), 40)]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            7028,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = crate::flow::turn::PhaseKind::Ending as usize;
        game.state.turn.current_step = 0;
        let hand = game.state.zones.zone_objects(ZoneType::Hand, player);
        let (printed, granted, plain) = (hand[0], hand[1], hand[2]);
        game.state[printed].keywords.insert(Keyword::Flash);
        let granted = game.move_object(granted, ZoneType::Exile);
        game.state.cast_permissions.grant(PlayGrant::new(
            granted,
            player,
            PlayDuration::ThisTurn,
            PlayTerms {
                play_lands: true,
                flash: true,
                ..Default::default()
            },
        ));
        let play = |object| Action::PlayLand {
            player,
            object,
            profile: SpellProfile::Front,
            route: None,
        };

        let actions = game.compute_player_actions(player);
        assert!(!actions.contains(&play(plain)));
        assert_eq!(
            game.execute_action(&play(plain)).unwrap_err().0,
            "cannot play land now"
        );
        for land in [printed, granted] {
            assert!(actions.contains(&play(land)));
            let mut branch = game.clone();
            let card = branch.state.card_of(land).unwrap();
            branch.execute_action(&play(land)).unwrap();
            assert_eq!(
                branch.state.zones.zone_of(branch.state.object_of(card)),
                Some(ZoneType::Battlefield)
            );
            assert!(branch.stack_is_empty());
            assert_eq!(branch.state.turn.lands_played, 1);
        }

        game.state.turn.active_player = PlayerId(1 - player.0);
        let actions = game.compute_player_actions(player);
        for land in [printed, granted] {
            assert!(!actions.contains(&play(land)));
            assert_eq!(
                game.execute_action(&play(land)).unwrap_err().0,
                "cannot play land now"
            );
        }
    }

    /// Airbend's grant is "you may cast" (CR 701.65a), and a land can't be
    /// cast (CR 305.9): an airbent land is never played, even by a Command
    /// naming its grant.
    #[test]
    fn an_airbent_land_cannot_be_played() {
        use crate::{flow::cast_permission::PlayRoute, state::card::SpellProfile};
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", BTreeMap::from([("Mountain".into(), 40)])),
                PlayerConfig::new("p1", BTreeMap::from([("Island".into(), 40)])),
            ],
            70_165,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = 1;
        game.state.turn.current_step = 0;
        game.scenario_clear_hand(player);
        let permanent = game
            .scenario_force_battlefield(player, "Mountain", true)
            .unwrap();
        let mountain = game.state.permanents[permanent].as_ref().unwrap().object;
        let arrival = game.move_object(mountain, ZoneType::Exile);
        game.grant_airbend_cast(arrival);
        let exiled = game.state.zones.zone_objects(ZoneType::Exile, player)[0];
        assert!(game
            .play_grants_on(exiled)
            .any(|(_, caster)| caster == player));
        game.scenario_refresh_priority().unwrap();
        assert!(!game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .any(|action| matches!(action, Action::PlayLand { .. })));
        let before = witness(&game);
        for route in [None, Some(PlayRoute::Grant(0))] {
            assert!(game
                .execute_action(&Action::PlayLand {
                    player,
                    object: exiled,
                    route,
                    profile: SpellProfile::Front,
                })
                .is_err());
            assert_eq!(witness(&game), before);
        }
    }

    /// Commands come from offers, but the executor still owns the
    /// face-vs-route rules: a land face is never cast or played for free,
    /// and a spell face is never played as a land.
    #[test]
    fn play_land_rejects_a_spell_face_and_a_free_route() {
        use crate::{flow::cast_permission::PlayRoute, state::card::SpellProfile};
        let deck = BTreeMap::from([
            ("Island".into(), 30),
            ("Tidal Errand".into(), 4),
            ("Kelp Hollow".into(), 4),
            ("Omniscience".into(), 2),
        ]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            419,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = 1;
        game.state.turn.current_step = 0;
        game.scenario_clear_hand(player);
        game.scenario_force_battlefield(player, "Omniscience", true)
            .unwrap();
        for name in ["Tidal Errand", "Kelp Hollow"] {
            game.scenario_force_card_in_hand(player, name).unwrap();
        }
        let in_hand = |game: &Game, name: &str| {
            *game
                .state
                .zones
                .zone_objects(ZoneType::Hand, player)
                .iter()
                .find(|object| game.state[**object].name == name)
                .unwrap()
        };
        let errand = in_hand(&game, "Tidal Errand");
        let hollow = in_hand(&game, "Kelp Hollow");
        let source = game
            .iter_battlefield_permanents(player)
            .find(|id| game.state[game.live_permanent(*id).object].name == "Omniscience")
            .unwrap();
        let permanent = game.live_permanent(source);
        let free = PlayRoute::Static {
            source: permanent.object,
            permanent_id: permanent.id,
            slot: 0,
            kind: None,
        };
        let before = witness(&game);
        for (object, profile, route) in [
            (errand, SpellProfile::Front, Some(PlayRoute::Hand)),
            (errand, SpellProfile::BackFace, Some(free)),
            (hollow, SpellProfile::Front, Some(free)),
            (hollow, SpellProfile::BackFace, Some(PlayRoute::Hand)),
            (hollow, SpellProfile::Adventure, Some(PlayRoute::Hand)),
        ] {
            assert!(
                game.execute_action(&Action::PlayLand {
                    profile,
                    player,
                    object,
                    route
                })
                .is_err(),
                "{profile:?} via {route:?}"
            );
            assert_eq!(witness(&game), before);
        }
        let card = game.state.card_of(errand).unwrap();
        assert!(game
            .execute_action(&Action::PlayLand {
                profile: SpellProfile::BackFace,
                player,
                object: errand,
                route: Some(PlayRoute::Hand),
            })
            .is_ok());
        assert!(game.state[game.state.object_of(card)].is_transformed());
    }

    /// A resolution cast (CR 608.2g) is authorized by the resolving
    /// instruction alone: an Adventure offered by a resolving effect never
    /// names the airbend grant the same exiled card holds at priority.
    #[test]
    fn a_resolution_cast_never_inherits_a_priority_route() {
        cast_concerted_care(PlayCost::WithoutPayingManaCost, "Cast Concerted Care");
    }

    #[test]
    fn resolution_cast_prices_the_adventure_in_energy() {
        cast_concerted_care(
            PlayCost::PayCountersManaValue(crate::state::permanent::CounterKind::Energy),
            "Cast Concerted Care by paying 2 energy counters",
        );
    }

    fn cast_concerted_care(cost: PlayCost, label: &str) {
        use crate::state::permanent::CounterKind;
        let energy = CounterKind::Energy;
        let pays_energy = cost == PlayCost::PayCountersManaValue(energy);
        use crate::{
            agent::observation::Observation,
            flow::decision::{CastOffer, Decision, Frame, OfferedCards, SuspendedResolution},
            state::card::SpellProfile,
        };
        let deck = BTreeMap::from([
            ("Plains".into(), 36),
            ("Bofur, Reliable Guardian".into(), 4),
        ]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            6_082,
            false,
        );
        game.keep_opening_hands();
        let player = game.active_player();
        game.state.turn.current_phase = 1;
        game.state.turn.current_step = 0;
        game.scenario_clear_hand(player);
        let target = game
            .scenario_force_battlefield(player, "Bofur, Reliable Guardian", true)
            .unwrap();
        let bofur = game
            .scenario_force_battlefield(player, "Bofur, Reliable Guardian", true)
            .unwrap();
        let bofur = game.state.permanents[bofur].as_ref().unwrap().object;
        let arrival = game.move_object(bofur, ZoneType::Exile);
        game.grant_airbend_cast(arrival);
        let exiled = game.state.zones.zone_objects(ZoneType::Exile, player)[0];
        assert!(game
            .play_grants_on(exiled)
            .any(|(_, caster)| caster == player));
        let cast = Action::CastSpell {
            player,
            object: exiled,
            route: None,
            flash_cleanup_sacrifice: false,
            profile: SpellProfile::Adventure,
        };
        game.state.suspended_decision = Some(SuspendedResolution {
            execution: Frame::new(player, vec![]).into(),
            decision: Decision::CastDuringResolution {
                player,
                spends: None,
                offer: CastOffer {
                    cost,
                    remaining: None,
                    ..CastOffer::new(OfferedCards::Objects(vec![exiled]))
                },
            },
        });
        if pays_energy {
            game.state.change_player_counters(player, energy, 1);
            let space = game.suspended_decision_action_space().unwrap();
            assert!(!space.actions.contains(&cast));
            assert!(space.actions.contains(&Action::SelectCard {
                player,
                object: exiled
            }));
            game.state.change_player_counters(player, energy, 1);
        }
        let space = game.suspended_decision_action_space().unwrap();
        assert!(space.actions.contains(&cast));
        game.publish_action_space(space);
        assert_eq!(game.resolved_play_route(&cast), None);
        let observation = Observation::for_player(&game, player);
        let option = observation
            .action_space
            .actions
            .iter()
            .find(|option| option.description.as_deref() == Some(label))
            .expect("the resolution offer names only its face");
        assert_eq!(option.play_route, None);
        assert_eq!(option.route_mana_value, None);
        assert_eq!(option.quota_type, None);
        let forged = Action::CastSpell {
            player,
            object: exiled,
            route: Some(crate::flow::cast_permission::PlayRoute::Grant(0)),
            flash_cleanup_sacrifice: false,
            profile: SpellProfile::Adventure,
        };
        assert_eq!(game.resolved_play_route(&forged), None);
        assert!(game.execute_decision_action(&forged).is_err());
        assert!(game.state.suspended_decision.is_some());
        let index = |game: &Game, action: &Action| {
            game.action_space()
                .unwrap()
                .actions
                .iter()
                .position(|offered| offered == action)
                .unwrap()
        };
        game.step(index(&game, &cast)).unwrap();
        // The spell is already on the stack before targeting and payment (CR 601.2a–h).
        let choose = Action::ChooseTarget {
            player,
            target: crate::state::game_object::Target::Permanent(target),
        };
        if game.action_space().unwrap().actions.contains(&choose) {
            game.step(index(&game, &choose)).unwrap();
        }
        let Some(crate::state::stack_object::StackObject::Spell(spell)) =
            game.state.stack_objects.last()
        else {
            panic!("the resolution cast puts Concerted Care on the stack");
        };
        assert_eq!(spell.answers.chosen.len(), 1);
        assert_eq!(game.state.players[player.0].counters.get(energy), 0);
        assert_eq!(spell.profile, SpellProfile::Adventure);
        assert!(game.play_grants_on(spell.object).next().is_none());
    }

    /// A resolving mode that creates one token reads "Create a"; one that
    /// creates several keeps its count. Either keeps how the token enters.
    #[test]
    fn a_mode_creating_tokens_names_its_count() {
        use crate::flow::decision::{Frame, SuspendedResolution};

        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", BTreeMap::from([("Mountain".into(), 40)])),
                PlayerConfig::new("p1", BTreeMap::from([("Island".into(), 40)])),
            ],
            1114,
            false,
        );
        game.keep_opening_hands();
        let player = PlayerId(0);
        *game.state.suspended_decision_mut() = Some(SuspendedResolution {
            execution: Frame::new(player, vec![]).into(),
            decision: Decision::ChooseOption {
                player,
                options: vec![
                    vec![Effect::create_tokens("token.goblin_1_1_r", 1)],
                    vec![Effect::create_tokens("token.goblin_1_1_r", 2)],
                    vec![Effect::CreateToken {
                        token: "token.goblin_1_1_r".into(),
                        count: EffectValue::Fixed(1),
                        tapped_and_attacking: false,
                        tapped: true,
                        base_pt: None,
                        attach_to: None,
                        attacking: false,
                        blocking: None,
                    }],
                    vec![Effect::CreateToken {
                        token: "token.goblin_1_1_r".into(),
                        count: EffectValue::Fixed(1),
                        tapped_and_attacking: true,
                        tapped: false,
                        base_pt: None,
                        attach_to: None,
                        attacking: false,
                        blocking: None,
                    }],
                    vec![Effect::create_tokens("token.food", 1)],
                ],
            },
        });
        assert_eq!(
            game.mode_description(0).as_deref(),
            Some("Create a Goblin token")
        );
        assert_eq!(
            game.mode_description(1).as_deref(),
            Some("Create 2 Goblin tokens")
        );
        assert_eq!(
            game.mode_description(2).as_deref(),
            Some("Create a tapped Goblin token")
        );
        assert_eq!(
            game.mode_description(3).as_deref(),
            Some("Create a Goblin token tapped and attacking")
        );
        assert_eq!(
            game.mode_description(4).as_deref(),
            Some("Create a Food token")
        );
    }
}
