//! A waiting occurrence owns the condition it matches and the body it will run.
//! Its object operands join exact nodes already projected for the acting viewer.
use super::{
    answer, nodes::EffectNode, program, AnswerLabel, EventWord, NodeData, PolicyInputError,
    Program, Projection,
};
use crate::decision_view::VisibleReference;
use crate::flow::trigger::DelayedTriggerEvent;

/// Use the printed rule's vocabulary. The exception is earthbend, whose
/// dies-or-is-exiled watcher is created by the rules rather than printed.
fn predicate(event: &DelayedTriggerEvent) -> Result<Program, PolicyInputError> {
    match event.as_delayed_event() {
        Some(printed) => program(&printed),
        None => Ok(vec![EventWord::DiesOrIsExiled.word()]),
    }
}

impl Projection<'_> {
    pub(super) fn delayed_triggers(&mut self) -> Result<(), PolicyInputError> {
        let game = self.game;
        for trigger in &game.state.delayed_triggers {
            let object = trigger.source_object();
            let definition = game
                .view_for_seat(self.viewer)
                .reference(object)
                .definition
                .map(crate::state::card::CardDefId)
                .or_else(|| {
                    if game.observed_face_down(object) || game.is_face_down_in_exile(object) {
                        return None;
                    }
                    game.observed_source_definition(object)
                });
            let node = self.node(
                NodeData::Effect(EffectNode {
                    viewer_controls: (trigger.controller == self.viewer).into(),
                    ..EffectNode::default()
                }),
                definition,
                trigger.effects.projection().tokens.clone(),
            );
            let programs = &mut self.nodes[node].programs;
            programs.push(predicate(&trigger.event)?);
            programs.push(program(&trigger.frequency)?);
            programs.push(program(&trigger.expiry)?);
            if let DelayedTriggerEvent::Leaves { watched, .. } = trigger.event {
                self.object_edge(node, watched, answer(AnswerLabel::Watched));
            }
            for binding in &trigger.remembered {
                if self.cards.contains_key(&binding.object) {
                    self.object_edge(node, binding.object, answer(AnswerLabel::Remembered));
                } else {
                    // A departed object keeps its last known information (CR 608.2h).
                    let reference = self
                        .game
                        .view_for_seat(self.viewer)
                        .reference(binding.object);
                    if reference != VisibleReference::default() {
                        let target = self.reference_node(binding.object, reference);
                        self.edge(node, target, answer(AnswerLabel::Remembered));
                    }
                }
            }
        }
        Ok(())
    }
}

#[test]
fn borrowed_delayed_predicates_preserve_printed_programs() {
    use crate::state::ability::{Actor, DelayedEvent, TriggerCondition, TurnStep};

    let condition = || Box::new(TriggerCondition::beginning_of(TurnStep::End, Actor::You));
    let game = super::tests::priority_fixture(&[]);
    let watched = game.state.latest_objects().next().unwrap().0;
    let leaves = |controller, or_exiled| DelayedTriggerEvent::Leaves {
        watched,
        controller,
        or_exiled,
    };
    for (event, waiting, code) in [
        (DelayedEvent::Dies, leaves(Actor::AnyPlayer, false), 1),
        (
            DelayedEvent::DiesUnderControl(Actor::Opponent),
            leaves(Actor::Opponent, false),
            1,
        ),
        (
            DelayedEvent::Whenever(condition()),
            DelayedTriggerEvent::Whenever(condition()),
            7,
        ),
        (
            DelayedEvent::OnYourNextTurn(condition()),
            DelayedTriggerEvent::OnTurn {
                turn: 3,
                any_player: false,
                condition: condition(),
            },
            10,
        ),
        (
            DelayedEvent::OnNextTurn(condition()),
            DelayedTriggerEvent::OnTurn {
                turn: 3,
                any_player: true,
                condition: condition(),
            },
            7,
        ),
    ] {
        assert_eq!(
            crate::agent::continuation::delayed_event_code(&waiting),
            code
        );
        let printed = program(&event).unwrap();
        assert_eq!(printed, program(&event.as_ref()).unwrap());
        assert_eq!(printed, predicate(&waiting).unwrap());
    }
    assert_eq!(
        predicate(&leaves(Actor::AnyPlayer, true)).unwrap(),
        vec![EventWord::DiesOrIsExiled.word()]
    );
}
