//! CR 726 (2026-11-06). In a two-seat game lethal damage ends the game
//! at state-based actions before a transfer can resolve (CR 104.2a).
//! There is no continuing game for the departure rule in CR 726.4.
use super::{
    event::GameEvent,
    game::Game,
    proposed_event::{EventBatch, EventBinding},
    trigger::ExileReturn,
    turn::StepKind,
};
use crate::state::{
    ability::{
        Actor, Effect, EffectValue, InlineTrigger, Per, PlayerSelector, TriggerCarrier,
        TriggerCondition, TriggerSubject, TurnStep,
    },
    game_object::{PlayerId, Target},
    predicate::CardPredicate,
};

impl Game {
    pub(crate) fn become_monarch(&mut self, to: PlayerId) -> Option<EventBatch> {
        let from = self.state.monarch;
        if from == Some(to) {
            return None;
        }
        self.state.set_monarch(to);
        self.emit(GameEvent::MonarchChanged { from, to });
        // CR 610.3. Return as part of this resolution, before its next instruction.
        let mut moves = Vec::new();
        self.collect_exile_returns(&mut moves, |link| {
            matches!(
                link.returns,
                ExileReturn::UntilOpponentBecomesMonarch { holder, .. } if holder != to
            )
        });
        (!moves.is_empty()).then(|| self.event_batch(EventBinding::None, moves))
    }

    /// CR 726.2 and 113.8. The monarch controls both source-less triggers.
    /// The draw is fixed. The transfer reads the creature's controller at
    /// resolution, using the exact permanent's last known information (CR 608.2h).
    pub(super) fn monarch_triggers(&mut self, event: &GameEvent) {
        let Some(monarch) = self.state.monarch else {
            return;
        };
        match event {
            GameEvent::StepStarted {
                step: StepKind::End,
            } if self.active_player() == monarch => {
                let draw = InlineTrigger::new(
                    TriggerCarrier::Condition(TriggerCondition::beginning_of(
                        TurnStep::End,
                        Actor::You,
                    )),
                    vec![Effect::DrawCards {
                        who: PlayerSelector::TriggeringPlayer,
                        count: EffectValue::Fixed(1),
                    }],
                );
                self.enqueue_inline_trigger(None, monarch, draw, None)
                    .player = Some(monarch);
            }
            GameEvent::CombatDamageToPlayers { hits } => {
                for hit in hits {
                    if hit.recipient != monarch || hit.amount <= 0 {
                        continue;
                    }
                    let Some(creature) = self.permanent_or_lki(hit.source) else {
                        continue;
                    };
                    let transfer = InlineTrigger::new(
                        TriggerCarrier::Condition(TriggerCondition::DealsCombatDamage {
                            subject: TriggerSubject::any(CardPredicate::creature()),
                            to: Some(Actor::You),
                            per: Per::Object,
                        }),
                        vec![Effect::BecomeMonarch {
                            player: PlayerSelector::TriggeringController,
                        }],
                    );
                    self.enqueue_inline_trigger(
                        None,
                        monarch,
                        transfer,
                        Some(Target::Permanent(creature)),
                    );
                }
            }
            _ => {}
        }
    }
}
