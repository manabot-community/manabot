//! CR 601.2a,g. Hand sources compete with the announcement and its other costs.
use super::*;

#[derive(Clone)]
pub(in crate::flow) struct HandMana {
    pub(super) sources: Vec<(ObjectId, usize)>,
    pub(super) slots: Vec<Vec<ObjectId>>,
}

impl HandMana {
    pub(super) fn equivalent(&self, game: &Game, a: ObjectId, b: ObjectId) -> bool {
        self.slots
            .iter()
            .all(|slot| slot.contains(&a) == slot.contains(&b))
            && game.interchangeable(a, b)
    }

    pub(super) fn append_actions(
        &self,
        game: &Game,
        player: PlayerId,
        payable: impl Fn(PaymentCandidate) -> bool,
        actions: &mut Vec<Action>,
    ) {
        let mut seen = Vec::new();
        for &(object, index) in &self.sources {
            let allowed = seen
                .iter()
                .find_map(|&(other, i, answer)| {
                    (index == i && self.equivalent(game, object, other)).then_some(answer)
                })
                .unwrap_or_else(|| {
                    let answer = payable(PaymentCandidate::ActivateCard(object, index));
                    seen.push((object, index, answer));
                    answer
                });
            if allowed {
                actions.extend(PaymentStep::ActivateCard(object, index).action(player));
            }
        }
    }
}

impl Game {
    pub(super) fn hand_mana_output(
        &self,
        player: PlayerId,
        object: ObjectId,
        index: usize,
    ) -> Option<Mana> {
        if !self.state.zones.contains(object, ZoneType::Hand, player) {
            return None;
        }
        let ability = self.card_ability_in_zone(player, self.state.card_of(object)?, index)?;
        if ability.restrictions.requires_priority() {
            return None;
        }
        self.check_activation_terms(player, object, &ability).ok()?;
        ability.hand_exile_mana().cloned()
    }

    fn possible_hand_sources(&self, player: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
        let has_grants = self.state.effects.has_card_ability();
        self.state
            .zone_cards(ZoneType::Hand, player)
            .filter_map(move |card| {
                let object = self.state.object_of(card);
                (has_grants
                    || self.state[object]
                        .copiable_face()
                        .activated_abilities
                        .iter()
                        .any(|a| a.zone == ActivationZone::Hand))
                .then_some(object)
            })
    }

    pub(in crate::flow) fn has_hand_mana(&self, player: PlayerId, excluded: ObjectId) -> bool {
        self.possible_hand_sources(player).any(|object| {
            object != excluded
                && self
                    .card_abilities(object, 0)
                    .any(|a| a.hand_exile_mana().is_some())
        })
    }

    fn hand_mana(
        &self,
        player: PlayerId,
        committed: impl Fn(ObjectId) -> bool,
    ) -> Option<HandMana> {
        let mut sources = Vec::new();
        for object in self.possible_hand_sources(player) {
            for (index, ability) in self.card_abilities(object, 0).enumerate() {
                if ability.hand_exile_mana().is_some()
                    && !committed(object)
                    && self.hand_mana_output(player, object, index).is_some()
                {
                    sources.push((object, index));
                }
            }
        }
        (!sources.is_empty()).then_some(HandMana {
            sources,
            slots: Vec::new(),
        })
    }

    pub(in crate::flow) fn spell_hand_mana(
        &self,
        player: PlayerId,
        object: ObjectId,
        asker: Asker<'_>,
        parts: &[CostComponent],
    ) -> Option<HandMana> {
        let mut hand = self.hand_mana(player, |id| id == object)?;
        hand.slots = self.hand_slots(player, object, Some(object), asker, parts);
        Some(hand)
    }

    fn hand_slots(
        &self,
        player: PlayerId,
        object: ObjectId,
        reserved: Option<ObjectId>,
        asker: Asker<'_>,
        parts: &[CostComponent],
    ) -> Vec<Vec<ObjectId>> {
        parts
            .iter()
            .filter_map(|part| self.hand_cost_candidates(player, object, reserved, asker, part))
            .flat_map(|(cards, count)| std::iter::repeat_n(cards, count))
            .collect()
    }

    pub(super) fn current_hand_mana(&self, player: PlayerId) -> Option<HandMana> {
        let Some((_, payment, _)) = self.paying().filter(|(p, _, _)| *p == player) else {
            return self.hand_mana(player, |_| false);
        };
        let (source, reserved) = self.payment_source_and_exclusion(&payment.operation);
        let object = source?;
        let mut hand = self.hand_mana(player, |id| {
            Some(id) == reserved || payment.reserved_hand_cards().any(|card| card == id)
        })?;
        let asker = match &payment.operation {
            Operation::Spell { cast, .. } => Asker::PendingSpell(cast.spell(&self.state[object])),
            Operation::Activation { .. } => Asker::if_present(source),
        };
        hand.slots = self.hand_slots(player, object, reserved, asker, &payment.owed);
        // Chosen cards stay in hand until paid. Singleton slots reserve them
        // while keeping the next unchosen cost first.
        hand.slots
            .extend(payment.reserved_hand_cards().map(|id| vec![id]));
        Some(hand)
    }

    pub(super) fn activation_hand_mana(
        &self,
        player: PlayerId,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
    ) -> Option<HandMana> {
        let (source, reserved) = self.payment_source_and_exclusion(operation);
        let object = source?;
        let mut hand = self.hand_mana(player, |id| Some(id) == reserved)?;
        let parts = self.cost_components(player, operation).ok()?;
        hand.slots = self.hand_slots(
            player,
            object,
            reserved,
            Asker::if_present(Some(object)),
            &parts,
        );
        Some(hand)
    }

    /// Pin the current hand cost to each candidate before testing the rest.
    /// Even a nonproducer can be the only alternative to discarding a Guide later.
    pub(in crate::flow) fn retain_payable_hand_choices(
        &self,
        player: PlayerId,
        payment: &Payment,
        choices: &mut Vec<ObjectId>,
    ) {
        if !payment.owes_mana() || self.current_hand_mana(player).is_none() {
            return;
        }
        let model = PaymentModel::current(self, player, None);
        choices.retain(|&card| {
            let mut after = model.clone();
            if let Some(hand) = after.coupled.as_mut().and_then(|c| c.hand.as_mut()) {
                if let Some(slot) = hand.slots.first_mut() {
                    slot.retain(|&id| id == card);
                }
            }
            self.model_covers_payment(player, payment, after, [None; 2], None)
        });
    }

    pub(in crate::flow) fn explicit_optional_mana(
        &self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> bool {
        self.offers_life_for_mana(player, cost)
            || self.life_to_mana_permission(player).is_some()
            || self.current_hand_mana(player).is_some()
    }

    pub(in crate::flow) fn activate_card_mana_ability(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        ability_index: usize,
    ) -> Result<(), AgentError> {
        let open = match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::Payment(progress)) => {
                progress.player == player
                    && progress.mana_abilities_open()
                    && matches!(progress.owed.first(), Some(CostComponent::Mana { .. }))
            }
            Some(
                decision @ Decision::ManaUpfront {
                    activation,
                    tap_remaining: 0,
                    departure_remaining: 0,
                    ..
                },
            ) => {
                decision.player() == player
                    && !activation.needs_x()
                    && activation.mana_cost.mana_value > 0
            }
            None => matches!(self.paying(), Some((payer, payment, CostComponent::Mana { .. }))
                if payer == player && payment.stage.mana_abilities_open()),
            _ => false,
        };
        if !open {
            return Err(AgentError("no open mana payment".into()));
        }
        let model = PaymentModel::current(self, player, None);
        let legal = model.coupled.as_ref().is_some_and(|coupled| {
            let owed = self.payment_obligations_for(player, &model);
            coupled.mana_abilities_open(&owed)
                && coupled
                    .hand
                    .as_ref()
                    .is_some_and(|hand| hand.sources.contains(&(object, ability_index)))
                && model
                    .problem(&self.pooled_mana(player), &owed)
                    .step_is_legal(PaymentCandidate::ActivateCard(object, ability_index))
        });
        if !legal {
            return Err(AgentError("illegal hand mana activation".into()));
        }
        let mana = self
            .hand_mana_output(player, object, ability_index)
            .ok_or_else(|| AgentError("missing hand mana source".into()))?;
        self.exile_for_hand_mana(player, object, &mana)?;
        self.resume_after_mana_production(player)
    }
}
