//! A block changes the interpretation of "you" or the chosen color. Only
//! the suffix and that binding need saving. Targets, scope and results stay
//! live throughout, including across decisions and nested child scopes.
use super::EffectFrame;
use crate::state::{
    ability::Effect, bound_program::BoundSegment, game_object::PlayerId, mana::Color,
    permanent::ValueChoice,
};
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FrameProgram {
    Bound { segment: BoundSegment, pc: usize },
    Owned(VecDeque<Effect>),
}

impl From<Vec<Effect>> for FrameProgram {
    fn from(effects: Vec<Effect>) -> Self {
        Self::Owned(effects.into())
    }
}

impl FrameProgram {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Effect> {
        let (first, second) = match self {
            Self::Bound { segment, pc } => (&segment.effects()[*pc..], &[][..]),
            Self::Owned(queue) => queue.as_slices(),
        };
        first.iter().chain(second)
    }

    pub(super) fn pop_front(&mut self) -> Option<Effect> {
        match self {
            Self::Bound { segment, pc } => {
                let effect = segment.effects().get(*pc)?;
                *pc += 1;
                Some(effect.clone())
            }
            Self::Owned(queue) => queue.pop_front(),
        }
    }

    pub(crate) fn edit(&mut self) -> &mut VecDeque<Effect> {
        match self {
            Self::Bound { segment, pc } => {
                let remaining = &segment.effects()[*pc..];
                let mut queue = VecDeque::with_capacity(remaining.len() + 1);
                queue.extend(remaining.iter().cloned());
                *self = Self::Owned(queue);
                self.edit()
            }
            Self::Owned(queue) => queue,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockReturn {
    PopForPlayer(PlayerId),
    NextColor {
        color: Option<Color>,
        iterating: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) suffix: FrameProgram,
    pub(crate) return_to: BlockReturn,
}

impl EffectFrame {
    pub(crate) fn programs(&self) -> impl Iterator<Item = (Option<BlockReturn>, &FrameProgram)> {
        std::iter::once((None, &self.program)).chain(
            self.blocks
                .iter()
                .rev()
                .map(|block| (Some(block.return_to), &block.suffix)),
        )
    }

    pub(crate) fn remaining(&self) -> impl Iterator<Item = &Effect> {
        self.programs().flat_map(|(_, program)| program.iter())
    }

    pub(crate) fn has_work(&self) -> bool {
        !self.blocks.is_empty() || self.program.iter().next().is_some()
    }

    fn enter_block(&mut self, effects: &[Effect], return_to: BlockReturn) {
        let suffix = std::mem::replace(&mut self.program, effects.to_vec().into());
        self.blocks.push(Block { suffix, return_to });
    }

    pub(in crate::flow) fn for_player(&mut self, actor: PlayerId, effects: &[Effect]) {
        self.enter_block(effects, BlockReturn::PopForPlayer(self.actor));
        self.actor = actor;
    }

    pub(in crate::flow) fn for_each_color(&mut self, effects: &[Effect]) {
        let mut color = match self.scope().chosen_value.as_deref() {
            Some(ValueChoice::Color(color)) => Some(*color),
            _ => None,
        };
        self.results_mut().counters_put = false;
        self.results_mut().counters_put_on.clear();
        self.blocks.reserve(Color::COLORS.len());
        let mut iterating = false;
        for next in Color::COLORS.into_iter().rev() {
            self.enter_block(effects, BlockReturn::NextColor { color, iterating });
            color = Some(next);
            iterating = true;
        }
        self.bind_color(color, iterating);
    }

    fn bind_color(&mut self, color: Option<Color>, iterating: bool) {
        self.scope_mut().chosen_value = color.map(|color| Box::new(ValueChoice::Color(color)));
        self.iterating_colors = iterating;
    }

    pub(super) fn leave_block(&mut self) -> bool {
        let Some(block) = self.blocks.pop() else {
            return false;
        };
        self.program = block.suffix;
        match block.return_to {
            BlockReturn::PopForPlayer(actor) => self.actor = actor,
            BlockReturn::NextColor { color, iterating } => self.bind_color(color, iterating),
        }
        true
    }
}
