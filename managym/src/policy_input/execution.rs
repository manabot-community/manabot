//! Public work that resumes after a choice during resolution.
use super::{
    answer, instructions::effect_program, nodes::EffectNode, number, program, runtime_facts,
    AnswerLabel, EdgeKind, EventWord, NodeData, PolicyInputError, Program, Projection, Span,
};
use crate::{
    cards::tokens::{name_value, TokenKind},
    flow::{
        decision::{
            BlockReturn, Decision, Execution, ResolutionTarget, ReturnAction, RootCompletion,
        },
        event::GameEvent,
    },
    state::{
        ability::{ContextMask, Effect},
        game_object::Target,
        zone::ZoneType,
    },
};

/// These instructions use the target bound before resolution.
fn uses_target(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| effect.reads_target())
}

impl Projection<'_> {
    /// A cast or replacement can own the prompt while the ability resolves.
    pub(super) fn link_resolving_ability(&mut self, holder: usize) {
        for id in self.view.game.resolving_abilities() {
            if let Some(&ability) = self.targets.get(&Target::StackAbility(id)) {
                self.edge(holder, ability, answer(AnswerLabel::Ability));
            }
        }
    }

    /// Edges address spans in the occurrence's first program. Each inserted
    /// list has its own rules-token delimiters.
    pub(super) fn instruction_span(&mut self, node: usize, text: Program) -> Span {
        let Some(body) = self.nodes[node].programs.first_mut() else {
            return self.program_span(node, text);
        };
        let start = body.len();
        body.extend(text);
        Span {
            text: 0,
            start,
            end: body.len(),
        }
    }

    fn resolution_target(
        &mut self,
        node: usize,
        span: Span,
        label: AnswerLabel,
        slot: ResolutionTarget,
        operand: usize,
    ) {
        let target = self.target(slot.target);
        let edge = self.instruction_edge(node, span, answer(label), target, operand);
        if slot.division > 0 {
            edge.literal.extend(number(slot.division));
        }
    }

    pub(super) fn resolving_choice(
        &mut self,
        frame: &Execution,
        choice: &Decision,
    ) -> Result<usize, PolicyInputError> {
        let node = self.resolving_node(frame, choice)?;
        // A move that only reorders a library asks its order beside an
        // empty batch; only a pending event is the prompt.
        if frame
            .batch
            .as_ref()
            .is_some_and(|batch| batch.cursor < batch.events.len())
        {
            self.event_prompt(frame)?;
            self.context.push((answer(AnswerLabel::Resolving), node));
        } else {
            self.ask_on(node);
        }
        Ok(node)
    }

    pub(super) fn resolving_node(
        &mut self,
        frame: &Execution,
        choice: &Decision,
    ) -> Result<usize, PolicyInputError> {
        let game = self.view.game;
        let source = frame.source_ref().or(frame.source());
        let definition = source.and_then(|id| self.view.reference(id).definition);
        let node = self.node(
            NodeData::Effect(EffectNode {
                viewer_controls: (frame.actor == self.view.viewer).into(),
                ..EffectNode::default()
            }),
            definition.map(crate::state::card::CardDefId),
            Vec::new(),
        );
        let mut context = ContextMask::NONE;
        // Bind any branch using the current target to its offered instructions.
        for (_, effects) in choice.instructions() {
            context = context | ContextMask::effects(effects);
            if !uses_target(effects) {
                continue;
            }
            let span = self.instruction_span(node, effect_program(effects)?);
            for slot in frame.active_targets() {
                self.resolution_target(node, span, AnswerLabel::Target, slot, 0);
            }
        }
        let iteration = frame
            .iteration
            .as_ref()
            .filter(|it| !it.remaining.is_empty());
        if let Some(it) = iteration {
            context = context | ContextMask::effects(&it.effects);
            let span = self.instruction_span(node, program(&it.effects)?);
            for (operand, slot) in it.remaining.iter().enumerate().filter(|(_, s)| s.legal) {
                self.resolution_target(node, span, AnswerLabel::Remaining, *slot, operand);
            }
        }
        // A block resumes with the saved actor. Color bindings still occupy
        // their original instruction spans in the 0.4.x token vocabulary.
        let mut requirement = frame.targets.active;
        let mut actor = frame.actor;
        for (binding, program) in frame.programs() {
            let color = match binding {
                Some(BlockReturn::PopForPlayer(player)) => {
                    actor = player;
                    None
                }
                Some(binding) => Some(binding.wire()),
                None => None,
            };
            for effect in color.iter().chain(program.iter()) {
                context = context | effect.context_reads();
                match effect {
                    Effect::SelectTargetRequirement { index } => {
                        requirement = frame.targets.clause_id(*index).ok_or_else(|| {
                            PolicyInputError::projection("unbound resolution cursor")
                        })?
                    }
                    _ => {
                        let effects = std::slice::from_ref(effect);
                        let span = self.instruction_span(node, effect_program(effects)?);
                        if uses_target(effects) {
                            for slot in frame
                                .targets
                                .slots
                                .iter()
                                .filter(|s| s.legal && s.clause == requirement)
                            {
                                self.resolution_target(node, span, AnswerLabel::Target, *slot, 0);
                            }
                        }
                        if actor != frame.actor {
                            let player = self.target(Target::Player(actor));
                            self.instruction_edge(
                                node,
                                span,
                                answer(AnswerLabel::Controller),
                                player,
                                0,
                            );
                        }
                    }
                }
            }
        }
        // Read the same value as the resolving instruction, including the
        // source's last known power after it leaves the battlefield.
        if source.is_some() && context.reads(ContextMask::SOURCE_POWER) {
            self.nodes[node]
                .programs
                .push(runtime_facts::source_power_program(|value| {
                    game.effect_value(value, frame)
                })?);
        }
        if let Some(object) = source {
            self.object_edge(node, object, (EdgeKind::Source, None));
        }
        if !frame.scope().selected.is_empty()
            && context.reads(ContextMask::SELECTED)
            && (frame.scope().selected_revealed
                || frame.scope().selected_from.as_ref().is_none_or(|from| {
                    !matches!(from.zone, ZoneType::Library | ZoneType::Hand)
                        || self.view.shares(from.owner)
                }))
        {
            for &object in &frame.scope().selected {
                self.object_edge(node, object, answer(AnswerLabel::Selected));
            }
        }
        match (&frame.return_to, frame.active_root()) {
            (ReturnAction::Event(event), _) => {
                let (event, player) = match event {
                    GameEvent::Scried { player } => ("GameEvent::Scried", player),
                    GameEvent::Proliferated { player } => ("GameEvent::Proliferated", player),
                    GameEvent::Surveilled { player } => ("GameEvent::Surveilled", player),
                    GameEvent::Connived { player } => ("GameEvent::Connived", player),
                    GameEvent::Investigated { player } => ("GameEvent::Investigated", player),
                    GameEvent::LibrarySearched { player } => ("GameEvent::LibrarySearched", player),
                    GameEvent::GaveGift { player } => ("GameEvent::GaveGift", player),
                    _ => return Err(PolicyInputError::projection("unknown operation completion")),
                };
                self.nodes[node]
                    .programs
                    .push(vec![(TokenKind::Variant as u16, name_value(event))]);
                let player = self.target(Target::Player(*player));
                self.edge(node, player, answer(AnswerLabel::Player));
            }
            (_, Some(RootCompletion::TakeCompanion(_))) => {
                self.nodes[node]
                    .programs
                    .push(vec![super::TextTerm::Companion.word()]);
            }
            (_, Some(RootCompletion::UnlockDoor { door, .. })) => {
                self.nodes[node].programs.push(vec![
                    EventWord::UnlocksDoor.word(),
                    super::designation_term(door.designation()).word(),
                ]);
            }
            (_, Some(RootCompletion::TurnFaceUp(_))) => {
                self.nodes[node]
                    .programs
                    .push(vec![EventWord::TurnsFaceUp.word()]);
            }
            _ => {}
        }
        Ok(node)
    }
}
