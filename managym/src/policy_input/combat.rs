//! Combatants, their defenders and the damage assigned so far this step.
use super::{
    answer, choices::unsupported, number, AnswerLabel, AskTerm, EdgeKind, PolicyInputError,
    Projection, TextTerm,
};
use crate::{
    agent::action::Action,
    flow::{game::CombatDamagePass, proposed_event::ProposedDamageTarget},
    state::game_object::Target,
};

impl Projection<'_> {
    pub(super) fn combat_relations(&mut self) {
        let game = self.view.game;
        let Some(combat) = &game.state.combat else {
            return;
        };
        for &(attacker, defender) in &combat.attack_targets {
            let Some(&source) = self.targets.get(&Target::Permanent(attacker)) else {
                continue;
            };
            if let Some(defender) = defender.and_then(|t| game.attack_target_subject(t)) {
                let target = self.target(defender);
                self.edge(source, target, (EdgeKind::Attacks, None));
            }
            if let Some(blockers) = combat.attacker_to_blockers.get(&attacker) {
                for &blocker in blockers {
                    if let Some(&node) = self.targets.get(&Target::Permanent(blocker)) {
                        self.edge(node, source, (EdgeKind::Blocks, None));
                    }
                }
            }
        }
    }

    pub(super) fn combat_damage(
        &mut self,
        pass: CombatDamagePass,
        assigned: &[i32],
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        let split = game
            .visit_combat_damage(pass, assigned, |source, target, amount| {
                let source = self.cards[&source];
                let target = match target {
                    ProposedDamageTarget::Player(seat) => self.targets[&Target::Player(seat)],
                    ProposedDamageTarget::Object(object) => self.cards[&object],
                };
                self.edge(source, target, answer(AnswerLabel::Damage))
                    .literal
                    .extend(number(amount));
            })
            .ok_or_else(|| {
                PolicyInputError::projection("combat damage assignments already complete")
            })?;
        self.ask_term = Some(AskTerm::CombatDamage);
        let holder = self.card(split.attacker)?;
        self.ask_on(holder);
        self.remaining = Some(split.remaining);
        if let Some(blocker) = split.blocker {
            let target = self.card(blocker)?;
            self.context.push((answer(AnswerLabel::Target), target));
        }
        if split.blocker.is_none() || split.last {
            let defender = game
                .state
                .permanent_of(split.attacker)
                .and_then(|id| game.state.combat.as_ref()?.defender(id))
                .and_then(|defender| game.attack_target_subject(defender));
            if let Some(defender) = defender {
                let target = self.target(defender);
                self.context.push((answer(AnswerLabel::Defender), target));
            } else if split.last {
                return Err(PolicyInputError::projection(
                    "missing combat damage defender",
                ));
            }
        }
        self.offers(actions, |_, action| {
            let Action::ChooseMode { mode, .. } = action else {
                return Err(unsupported(action));
            };
            let words = match (split.blocker, *mode) {
                (Some(_), amount) => number(amount as i32),
                (None, 0) => vec![TextTerm::Decline.word()],
                (None, _) => number(split.remaining),
            };
            Ok((words, None))
        })
    }
}
