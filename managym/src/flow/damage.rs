// damage.rs
// Damage application, life changes, and cleanup.

use super::history_reads::{HistoryMask, PlayerHistoryFact};
use crate::{
    agent::action::AgentError,
    flow::{
        event::{CombatPlayerHit, DamageTarget, EventSubject, GameEvent},
        game::Game,
        proposed_event::{EventResult, ProposedDamageTarget, ProposedEvent},
        statics::Asker,
        trigger::{DelayedTrigger, DelayedTriggerEvent},
    },
    state::{
        ability::{DelayedExpiry, Whose},
        card::{Keyword, Keywords, StaticAbility},
        effect::Modification,
        game_object::{AbilitySource, ObjectId, PermanentId, PlayerId, Target},
        permanent::CounterKind,
        predicate::CardPredicate,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

/// CR 120.3d: this source's damage to a creature is `-1/-1` counters.
fn deals_damage_as_counters(keywords: Keywords) -> bool {
    keywords.has(Keyword::Wither) || keywords.has(Keyword::Infect)
}

impl Game {
    /// The consequences a batch's surviving damage proposes once its
    /// replacements settle: CR 120.3d wither and infect `-1/-1` counters on
    /// damaged creatures, CR 120.3b infect poison counters on damaged
    /// players, then CR 119.9 / 120.3f lifelink gains (one per source across
    /// simultaneous recipients). Proposing them after prevention and doubling
    /// but before committing any member lets counter and life replacements
    /// apply, and a gain's replacement choice also suspends the damage.
    pub(super) fn damage_consequences(
        &self,
        events: &super::proposed_event::EventGraph,
    ) -> Vec<ProposedEvent> {
        let mut counters = Vec::new();
        let mut gains: Vec<(ObjectId, PlayerId, i32)> = Vec::new();
        for event in events.iter() {
            let ProposedEvent::Damage {
                source: Some(source),
                target,
                amount,
                combat,
                ..
            } = event.event
            else {
                continue;
            };
            if amount <= 0 {
                continue;
            }
            let keywords = self.source_keywords(source);
            let placed = match target {
                // One set of counters from a source with both (CR 702.90e).
                ProposedDamageTarget::Object(target)
                    if deals_damage_as_counters(keywords)
                        && self
                            .lookup_current_permanent(target)
                            .is_ok_and(|id| self.layer_view(id).is_creature()) =>
                {
                    Some(CounterKind::MinusOneMinusOne)
                }
                ProposedDamageTarget::Player(_) if keywords.has(Keyword::Infect) => {
                    Some(CounterKind::Poison)
                }
                _ => None,
            };
            // CR 120.3g / 702.164c: combat damage to a player also gives
            // poison counters equal to the source's total toxic value.
            if combat && matches!(target, ProposedDamageTarget::Player(_)) {
                let toxic = self.source_toxic_value(source);
                if toxic > 0 {
                    if let Some(placement) = self.source_controller(source).and_then(|by| {
                        ProposedEvent::damage_counters(target, CounterKind::Poison, toxic, by, true)
                    }) {
                        counters.push(placement);
                    }
                }
            }
            if let Some(kind) = placed {
                // CR 120.3: the source's controller places them.
                if let Some(placement) = self
                    .source_controller(source)
                    .and_then(|by| ProposedEvent::damage_counters(target, kind, amount, by, combat))
                {
                    counters.push(placement);
                }
            }
            if !keywords.has(Keyword::Lifelink) {
                continue;
            }
            let Some(controller) = self.source_controller(source) else {
                continue;
            };
            if let Some(total) = gains.iter_mut().find(|total| total.0 == source) {
                total.2 = total.2.saturating_add(amount);
            } else {
                gains.push((source, controller, amount));
            }
        }
        counters.extend(gains.into_iter().map(|(source, player, delta)| {
            ProposedEvent::LifeChange {
                lifelink: Some(source),
                player,
                delta,
            }
        }));
        counters
    }

    /// Excess after replacement, measured against the greatest lethal amount of
    /// any applicable type (CR 120.10).
    /// Deathtouch makes one remaining damage lethal (CR 120.4a).
    fn excess_for_damage(
        &self,
        permanent_id: PermanentId,
        view: &crate::flow::statics::Characteristics,
        amount: i32,
        deathtouch: bool,
    ) -> i32 {
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return 0;
        };
        // The greatest lethal amount among the object's types sets the excess.
        let mut lethal = 0;
        if view.is_creature() {
            let remaining = (view.toughness - permanent.damage).max(0);
            lethal = lethal.max(if deathtouch {
                remaining.min(1)
            } else {
                remaining
            });
        }
        if view.types.is_planeswalker() {
            lethal = lethal.max(permanent.counter_count(CounterKind::Loyalty));
        }
        if view.types.is_battle() {
            lethal = lethal.max(permanent.counter_count(CounterKind::Defense));
        }
        (amount - lethal).max(0)
    }

    /// CR 120.4a: "excess damage is dealt to that permanent's controller
    /// instead". The lethal share is fixed before replacement and prevention
    /// (CR 120.10) and both shares are proposed in the same batch.
    pub(crate) fn split_excess_to_controller(&self, event: ProposedEvent) -> Vec<ProposedEvent> {
        let ProposedEvent::Damage {
            source,
            target: ProposedDamageTarget::Object(object),
            amount,
            combat,
            cant_be_prevented,
        } = event
        else {
            return vec![event];
        };
        let Ok(permanent_id) = self.lookup_current_permanent(object) else {
            return vec![event];
        };
        let deathtouch =
            source.is_some_and(|source| self.source_keywords(source).has(Keyword::Deathtouch));
        let view = self.layer_view(permanent_id);
        let excess = self.excess_for_damage(permanent_id, &view, amount, deathtouch);
        let controller = self.state.permanents[permanent_id]
            .as_ref()
            .map(|permanent| permanent.controller);
        let (Some(controller), true) = (controller, excess > 0) else {
            return vec![event];
        };
        let mut events = Vec::with_capacity(2);
        if amount > excess {
            events.push(ProposedEvent::Damage {
                source,
                target: ProposedDamageTarget::Object(object),
                amount: amount - excess,
                combat,
                cant_be_prevented,
            });
        }
        events.push(ProposedEvent::Damage {
            source,
            target: ProposedDamageTarget::Player(controller),
            amount: excess,
            combat,
            cant_be_prevented,
        });
        events
    }

    /// The life a player loses to `amount` damage after replacements of the
    /// resulting life loss (CR 120.3a, 614.1a). The loss modifiers apply in
    /// printed order and the damage-life floor clamps the result, rather than
    /// offering the affected player an order (CR 616.1) as a `LifeChange`
    /// event would; only a `DamageLifeFloor` effect on the same player could
    /// tell the difference.
    fn damage_life_loss(&self, player: PlayerId, amount: i32) -> i32 {
        if !self.may_have_printed_replacements() {
            return amount;
        }
        self.functioning_replacements(None)
            .fold(amount, |lost, (_, controller, _, effect)| match effect {
                crate::state::card::ReplacementEffect::ModifyLifeLoss {
                    who,
                    multiplier,
                    additional,
                } if who.includes(controller, player) => {
                    lost.saturating_mul(*multiplier).saturating_add(*additional)
                }
                _ => lost,
            })
    }

    pub(crate) fn commit_damage(
        &mut self,
        source: Option<ObjectId>,
        target: ProposedDamageTarget,
        amount: i32,
        combat: bool,
    ) -> EventResult {
        let mut result = EventResult::default();
        if amount <= 0 {
            return result;
        }
        let keywords = source
            .map(|object| self.source_keywords(object))
            .unwrap_or_default();
        let source_has_deathtouch = keywords.has(Keyword::Deathtouch);
        let combat_source = combat
            .then(|| source.and_then(|object_ref| self.object_event_ref(object_ref)))
            .flatten();

        match target {
            ProposedDamageTarget::Player(player) => {
                // Damage is still dealt to a player whose life total can't
                // change; only the life loss doesn't happen (CR 119.7).
                self.player_damage_capture(source, player, amount);
                // CR 120.3b: infect gives poison instead of losing life.
                let locked = keywords.has(Keyword::Infect) || self.life_total_cant_change(player);
                let floored = self.player_has(player, &Modification::DamageLifeFloor);
                let lost = if locked {
                    amount
                } else {
                    self.damage_life_loss(player, amount)
                };
                let Some(life) = self.state.life_mut(player) else {
                    return result;
                };
                let old_life = *life;
                if !locked {
                    // The floor holds only a life total still at 1 or more.
                    let floor = if floored && old_life >= 1 {
                        1
                    } else {
                        i32::MIN
                    };
                    *life = life.saturating_sub(lost).max(floor);
                }
                let new_life = *life;
                let history = self.state.record_player(
                    player,
                    if combat {
                        PlayerHistoryFact::CombatDamageTaken
                    } else {
                        PlayerHistoryFact::NoncombatDamageTaken
                    },
                );
                if combat {
                    history.combat_damage_taken += amount as u32;
                } else {
                    history.noncombat_damage_taken += amount as u32;
                }
                if let Some(source) = source.filter(|_| combat) {
                    result.combat_hit = Some(CombatPlayerHit {
                        source,
                        recipient: player,
                        amount,
                    });
                    // Combat damage comes only from creatures on the
                    // battlefield (CR 510.1), so the source has a snapshot.
                    let snapshot = self.snapshot_current_permanent(source);
                    debug_assert!(
                        snapshot.is_some(),
                        "combat source {source:?} off battlefield"
                    );
                    if let Some(source) = snapshot {
                        self.state
                            .record_combat_hit_source(super::turn::CombatHitSource {
                                player,
                                source,
                            });
                    }
                }

                self.emit(GameEvent::DamageDealt {
                    source,
                    target: DamageTarget::Player(player),
                    amount: amount as u32,
                    combat,
                    only_target: false,
                    excess: 0,
                    recipient_toughness: None,
                });
                if let Some(source) = combat_source {
                    self.emit_observation_event(GameEvent::CombatDamageDealt {
                        source,
                        target: EventSubject::Player(player),
                        amount: amount as u32,
                    });
                }
                if old_life != new_life {
                    self.emit(GameEvent::LifeChanged {
                        player,
                        old: old_life,
                        new: new_life,
                        gain_ordinal: 0,
                    });
                }
            }
            ProposedDamageTarget::Object(object_ref) => {
                let Ok(permanent_id) = self.lookup_current_permanent(object_ref) else {
                    return result;
                };
                // CR 120.3: a permanent with several of these types receives
                // every applicable result, but this remains one damage event.
                let view = self.layer_view(permanent_id);
                result.excess_damage = Some(self.excess_for_damage(
                    permanent_id,
                    &view,
                    amount,
                    source_has_deathtouch,
                ));
                let event_target = self.object_event_ref(object_ref);
                if self
                    .pool_history_reads
                    .reads(HistoryMask::DAMAGE_RECEIVED_AMOUNT)
                {
                    self.state.record_damage_received(object_ref, amount as u32);
                }
                if let Some(source) = source {
                    self.state.damage_history_mut().record(source, object_ref);
                    if self
                        .pool_history_reads
                        .reads(HistoryMask::DAMAGE_CONTROLLERS)
                    {
                        if let Some(controller) = self.source_controller(source) {
                            self.state.record_damage_controller(controller, object_ref);
                        }
                    }
                }
                if view.is_creature() && deals_damage_as_counters(keywords) {
                    self.state
                        .mark_wither_damage(permanent_id, source_has_deathtouch);
                } else if view.is_creature() {
                    self.state
                        .mark_damage(permanent_id, amount, source_has_deathtouch);
                } else {
                    self.state.mark_dealt_damage(permanent_id);
                }
                if view.types.is_planeswalker() {
                    self.change_counter_total(permanent_id, CounterKind::Loyalty, -amount);
                }
                if view.types.is_battle() {
                    self.change_counter_total(permanent_id, CounterKind::Defense, -amount);
                }
                let only_target = !combat
                    && source
                        .and_then(|source| self.spell_on_stack(source))
                        .is_some_and(|spell| {
                            let chosen = spell.answers.chosen.as_slice();
                            !chosen.is_empty()
                                && chosen
                                    .iter()
                                    .all(|target| *target == Target::Permanent(permanent_id))
                        });
                self.emit(GameEvent::DamageDealt {
                    source,
                    target: DamageTarget::Permanent(permanent_id),
                    amount: amount as u32,
                    combat,
                    only_target,
                    excess: result.excess_damage.unwrap_or(0).max(0) as u32,
                    recipient_toughness: view.is_creature().then_some(view.toughness),
                });
                if let (Some(source), Some(target)) = (combat_source, event_target) {
                    self.emit_observation_event(GameEvent::CombatDamageDealt {
                        source,
                        target: EventSubject::Object(target),
                        amount: amount as u32,
                    });
                }
            }
        }

        if let Some(source) =
            source.filter(|_| self.pool_history_reads.reads(HistoryMask::DAMAGE_DEALT_LOG))
        {
            self.record_damage_dealt_by(source, combat, amount as u32);
        }
        if let Some(source) = source {
            if let Ok(permanent) = self.lookup_current_permanent(source) {
                self.state.record_damage_dealt(permanent);
                if self.pool_history_reads.reads(HistoryMask::SOURCE_DAMAGE) {
                    self.state.record_damage_ever_dealt(permanent);
                }
            }
        }
        if let Some(source) = source.filter(|_| combat) {
            if let Ok(permanent) = self.lookup_current_permanent(source) {
                self.state.record_combat_damage_dealt(permanent);
            }
            result.combat_damage = Some((source, amount as u32));
        }
        result.committed = true;
        result
    }

    /// Log one damage event with its source's controller and colors as dealt.
    fn record_damage_dealt_by(&mut self, source: ObjectId, combat: bool, amount: u32) {
        let Some(controller) = self.source_controller(source) else {
            return;
        };
        let colors = self.source_color_bits(source);
        self.state
            .record_damage_dealt_log(super::turn::RecordedDamageDealt {
                controller,
                combat,
                amount,
                colors,
                source: self
                    .pool_history_reads
                    .reads(HistoryMask::DAMAGE_SOURCES)
                    .then_some(source),
            });
    }

    pub(crate) fn change_life(&mut self, player: PlayerId, delta: i32) -> Result<bool, AgentError> {
        self.apply_immediate_event(ProposedEvent::LifeChange {
            player,
            delta,
            lifelink: None,
        })
    }

    pub(super) fn can_gain_life(&self, player: PlayerId) -> bool {
        !self.life_total_cant_change(player)
            && !self.player_has(player, &Modification::CantGainLife)
    }

    /// Apply the change and return the signed amount that actually occurred.
    pub(crate) fn commit_life_change(&mut self, player: PlayerId, delta: i32) -> i32 {
        let blocked = if delta > 0 {
            !self.can_gain_life(player)
        } else {
            self.life_total_cant_change(player)
        };
        if delta == 0 || blocked {
            return 0;
        }
        let Some(life) = self.state.life_mut(player) else {
            return 0;
        };
        let old_life = *life;
        *life = life.saturating_add(delta);
        let new_life = *life;
        if old_life == new_life {
            return 0;
        }
        self.emit(GameEvent::LifeChanged {
            player,
            old: old_life,
            new: new_life,
            gain_ordinal: 0,
        });
        new_life - old_life
    }
    pub(crate) fn clear_damage(&mut self) {
        let mut keepers = Vec::new();
        self.for_each_functioning_static(None, |source, ability| {
            if matches!(ability, StaticAbility::KeepMarkedDamage) {
                keepers.extend(source.permanent);
            }
        });
        for index in 0..self.state.permanents.len() {
            let permanent_id = PermanentId(index);
            if keepers.contains(&permanent_id) {
                continue;
            }
            self.state.clear_damage(permanent_id);
        }
    }

    /// Effective total toxic value (CR 702.164b), falling back to LKI if the
    /// source left the battlefield.
    fn source_toxic_value(&self, source: ObjectId) -> i32 {
        match self.lookup_current_permanent(source) {
            Ok(id) => self.with_layer_view(id, |v| v.toxic_value()),
            Err(_) => self
                .object_lki(source)
                .map_or(0, |lki| i32::from(lki.battlefield.toxic)),
        }
    }

    /// Damage-source keywords include until-EOT grants while the source is
    /// on the battlefield (Enter the Avatar State's lifelink), and static
    /// grants to a resolving spell (Lo and Li's Lesson spells).
    fn source_keywords(&self, source: ObjectId) -> Keywords {
        if let Ok(permanent_id) = self.lookup_current_permanent(source) {
            return self.with_layer_view(permanent_id, |v| v.keywords);
        }
        if let Some(lki) = self.object_lki(source) {
            return lki.keywords;
        }
        if let Some(spell) = self.spell_on_stack(source) {
            return self.spell_keywords(source, spell.controller);
        }
        self.state.source_base(source).1.keywords
    }

    /// The sources of damage a player may choose (CR 609.7a), as `(offered,
    /// source)`: permanents, spells on the stack, command-zone objects, and
    /// whatever a stacked, delayed or waiting ability or prevention effect
    /// refers to. A referred source that has left its zone is offered as its
    /// card's public appearance; a departed token or a card now hidden has
    /// nothing to offer.
    pub(super) fn damage_source_choices(&self) -> Vec<(ObjectId, ObjectId)> {
        let permanents = [PlayerId(0), PlayerId(1)]
            .into_iter()
            .flat_map(|player| self.battlefield_permanents(player))
            .filter_map(|id| self.permanent_object(id));
        let stacked = self
            .state
            .stack_objects
            .iter()
            .filter_map(|item| match item {
                StackObject::Spell(spell) => Some(spell.object),
                StackObject::ActivatedAbility(ability) => Some(ability.source_object),
                StackObject::TriggeredAbility(ability) => {
                    ability.source_identity.map(AbilitySource::object)
                }
            });
        let command = self
            .functioning_command_objects(None)
            .map(|(_, object)| object);
        let waiting = self
            .state
            .pending_triggers
            .iter()
            .filter_map(|trigger| trigger.source_identity)
            .chain(
                self.state
                    .delayed_triggers
                    .iter()
                    .map(|trigger| trigger.source_identity),
            )
            .map(AbilitySource::object)
            .chain(
                self.state
                    .effects
                    .iter()
                    .filter(|record| matches!(record.modification, Modification::Replacement(_)))
                    .filter_map(|record| record.source_object),
            );
        let mut choices: Vec<(ObjectId, ObjectId)> = Vec::new();
        for source in permanents.chain(stacked).chain(command).chain(waiting) {
            let offered = match self.state.live(source) {
                Some(live) => live,
                None => {
                    let Some(card) = self.state.card_id(source) else {
                        continue;
                    };
                    let current = self.state.object_of(card);
                    match self.state.zones.zone_of(current) {
                        Some(ZoneType::Graveyard | ZoneType::Exile | ZoneType::Command)
                            if !self.view_for_seat(PlayerId(0)).hides_exiled_card(current)
                                && !self.view_for_seat(PlayerId(1)).hides_exiled_card(current) =>
                        {
                            current
                        }
                        _ => continue,
                    }
                }
            };
            if !choices.iter().any(|(taken, _)| *taken == offered) {
                choices.push((offered, source));
            }
        }
        choices
    }

    pub(crate) fn source_controller(&self, source: ObjectId) -> Option<PlayerId> {
        if let Ok(id) = self.lookup_current_permanent(source) {
            return Some(self.state.permanents[id].as_ref()?.controller);
        }
        if let Some(controller) = self.spell_controller(source) {
            return Some(controller);
        }
        self.object_lki(source)
            .map(|lki| lki.controller)
            .or_else(|| {
                self.state
                    .objects
                    .provenance(source)
                    .map(|(_, owner, _)| owner)
            })
    }

    /// A damage source matches as it is or last existed, including the
    /// controller and face of the spell that actually dealt the damage.
    pub(super) fn damage_source_in_scope(
        &self,
        whose: Whose,
        predicate: Option<&CardPredicate>,
        you: PlayerId,
        asker_source: ObjectId,
        damage_source: Option<ObjectId>,
    ) -> bool {
        if whose.is_any() && predicate.is_none() {
            return true;
        }
        let Some(damage_source) = damage_source else {
            return false;
        };
        self.source_controller(damage_source)
            .is_some_and(|controller| {
                whose.matches(you, controller, || {
                    self.object_lki(damage_source)
                        .map(|lki| lki.owner)
                        .or_else(|| {
                            self.state
                                .objects
                                .provenance(damage_source)
                                .map(|(_, owner, _)| owner)
                        })
                })
            })
            && predicate.is_none_or(|predicate| {
                self.spell_matches_predicate(damage_source, predicate, Asker::Source(asker_source))
            })
    }

    #[cfg(test)]
    pub(crate) fn gain_life(&mut self, player: PlayerId, amount: i32) {
        if amount > 0 {
            self.change_life(player, amount).unwrap();
        }
    }

    /// The cleanup step (CR 514.2): "until end of turn" and "this turn"
    /// effects end. Turn history lasts until the turn rolls over.
    pub(crate) fn end_turn_modifiers(&mut self) {
        self.end_turn_effects();
        // "Until end of turn" control reverting is seen by this turn's delayed
        // watchers before they expire (CR 514.2, 603.7).
        self.process_game_events();
        self.expire_turn_cast_grants();
        self.end_skipped_combat_phases(self.active_player());
        let active = self.active_player();
        let round = self.state.turn.own_turn_round(active.0);
        // CR 603.7b: a wait for "your next turn" ends with that turn, even
        // one that ended before its end step (CR 725.1).
        let turn_number = self.state.turn.turn_number;
        let ends = |trigger: &DelayedTrigger| {
            trigger.expiry == DelayedExpiry::ThisTurn
                || match trigger.event {
                    DelayedTriggerEvent::OnTurn {
                        turn,
                        any_player: true,
                        ..
                    } => turn <= turn_number,
                    DelayedTriggerEvent::OnTurn { turn, .. } => {
                        trigger.controller == active && turn <= round
                    }
                    _ => false,
                }
        };
        if self.state.delayed_triggers.iter().any(ends) {
            self.state
                .delayed_triggers_mut()
                .retain(|trigger| !ends(trigger));
        }
    }
}
