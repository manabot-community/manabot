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

    fn hand_mana(
        &self,
        player: PlayerId,
        committed: impl Fn(ObjectId) -> bool,
    ) -> Option<HandMana> {
        let mut sources = Vec::new();
        for card in self.state.zone_cards(ZoneType::Hand, player) {
            let object = self.state.object_of(card);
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
        let object = self.payment_source_object(&payment.operation)?;
        let (reserved, asker) = match &payment.operation {
            Operation::Spell { cast, .. } => (
                Some(object),
                Asker::PendingSpell(cast.spell(&self.state[object])),
            ),
            Operation::Activation { ability, .. } => (
                (ability.source_leaves() || ability.discards_source()).then_some(object),
                Asker::if_present(Some(object)),
            ),
        };
        let chosen = |id| {
            payment
                .receipt
                .paid_as(How::Discarded)
                .chain(payment.receipt.reserved_hand_exiles())
                .any(|card| card == id)
        };
        let mut hand = self.hand_mana(player, |id| Some(id) == reserved || chosen(id))?;
        hand.slots = self.hand_slots(player, object, reserved, asker, &payment.owed);
        for slot in &mut hand.slots {
            slot.retain(|&id| !chosen(id));
        }
        // A chosen card stays in hand until costs are actually paid.
        hand.slots.extend(
            payment
                .receipt
                .paid_as(How::Discarded)
                .chain(payment.receipt.reserved_hand_exiles())
                .map(|id| vec![id]),
        );
        Some(hand)
    }

    pub(super) fn activation_hand_mana(
        &self,
        player: PlayerId,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
    ) -> Option<HandMana> {
        let Operation::Activation { ability, .. } = operation else {
            return None;
        };
        let ability = ability.borrow();
        let object = self.payment_source_object(operation)?;
        let reserved = (ability.source_leaves() || ability.discards_source()).then_some(object);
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
        let model = self.payment_model(player, None);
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

    pub(super) fn append_hand_mana(
        &self,
        player: PlayerId,
        model: &PaymentModel<'_>,
        actions: &mut Vec<Action>,
    ) {
        let Some(coupled) = &model.coupled else {
            return;
        };
        let Some(hand) = &coupled.hand else { return };
        let owed = self.payment_obligations_for(player, model);
        if !coupled.mana_abilities_open(&owed) {
            return;
        }
        let mut seen = Vec::new();
        for &(object, ability_index) in &hand.sources {
            let payable = seen
                .iter()
                .find_map(|&(other, index, answer)| {
                    (index == ability_index && hand.equivalent(self, object, other))
                        .then_some(answer)
                })
                .unwrap_or_else(|| {
                    coupled.payable_after(
                        self.pooled_mana(player),
                        owed.clone(),
                        PaymentCandidate::ActivateCard(object, ability_index),
                    )
                });
            seen.push((object, ability_index, payable));
            if payable {
                actions.push(Action::ActivateCardAbility {
                    player,
                    object,
                    ability_index,
                });
            }
        }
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
        let mut actions = Vec::new();
        if open {
            self.append_hand_mana(player, &self.payment_model(player, None), &mut actions);
        }
        if !actions.contains(&Action::ActivateCardAbility {
            player,
            object,
            ability_index,
        }) {
            return Err(AgentError("illegal hand mana activation".into()));
        }
        let mana = self
            .hand_mana_output(player, object, ability_index)
            .ok_or_else(|| AgentError("missing hand mana source".into()))?;
        self.exile_for_hand_mana(player, object, &mana)?;
        self.resume_after_mana_production(player)
    }
}
