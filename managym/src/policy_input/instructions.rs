//! The source spans of the effective spell or ability. A requirement index
//! addresses the flattened selected text; the policy sees its original bullet.
use super::{program, PolicyInputError, Program, Span};
use crate::cards::tokens::TokenKind;
use crate::{
    flow::resolution::stacked_trigger_rule,
    state::{
        ability::{ContextMask, Effect, Program as AbilityProgram},
        bound_program::{BoundProgram, SegmentKind},
        stack_object::StackObject,
    },
};
use std::borrow::Cow;

/// A mode borrowing abilities binds the exiled printing by catalog reference.
pub(super) fn effect_program(effects: &[Effect]) -> Result<Program, PolicyInputError> {
    if let [Effect::HaveAbilitiesOf { definition }] = effects {
        return Ok(vec![
            (
                TokenKind::Variant as u16,
                crate::cards::tokens::name_value("Effect::HaveAbilitiesOf"),
            ),
            definition
                .catalog_id()
                .map_or((TokenKind::Null as u16, 0), |id| {
                    (TokenKind::DefinitionRef as u16, id.0 as i32)
                }),
        ]);
    }
    program(&effects)
}

pub(super) struct Instructions<'a> {
    spans: Vec<Cow<'a, [Effect]>>,
    whole: bool,
    bound: Option<&'a BoundProgram>,
}

impl<'a> Instructions<'a> {
    pub fn whole(effects: &'a [Effect]) -> Self {
        Self {
            spans: vec![Cow::Borrowed(effects)],
            whole: true,
            bound: None,
        }
    }

    pub fn bound(bound: &'a BoundProgram) -> Self {
        let spliced = bound.has_splice();
        Self {
            spans: bound
                .segments()
                .iter()
                .map(|segment| segment.displayed(spliced))
                .collect(),
            whole: !spliced
                && bound
                    .segments()
                    .first()
                    .is_some_and(|s| s.kind() == SegmentKind::Main),
            bound: Some(bound),
        }
    }

    pub fn stack(item: &'a StackObject) -> Self {
        match item {
            StackObject::Spell(s) => Self::bound(&s.bound),
            StackObject::ActivatedAbility(a) => Self {
                // Stacked activations have historically used one span for
                // their captured instructions, including modal activations.
                spans: vec![a.bound.displayed()],
                whole: true,
                bound: Some(&a.bound),
            },
            StackObject::TriggeredAbility(t) => {
                Self::of(stacked_trigger_rule(t).program, &t.chosen_modes)
            }
        }
    }

    /// Whether the selected instructions read `read`, from the face the
    /// policy input already resolved (a pending copy's original may have left).
    pub fn reads(&self, read: ContextMask) -> bool {
        if let Some(bound) = self.bound {
            return bound.context_reads().reads(read);
        }
        ContextMask::effects(self.spans.iter().flat_map(|span| span.iter())).reads(read)
    }

    pub fn of(program: &'a AbilityProgram, chosen: &[usize]) -> Self {
        match program {
            AbilityProgram::Effects(effects) => Self::whole(effects),
            AbilityProgram::Modes(rule) => Self {
                spans: chosen
                    .iter()
                    .map(|&mode| Cow::Borrowed(rule.modes[mode].as_slice()))
                    .collect(),
                whole: false,
                bound: None,
            },
        }
    }

    fn clause(&self, requirement: usize) -> Result<(usize, usize), PolicyInputError> {
        if let Some(bound) = self.bound {
            let id = bound.clause_id(requirement).ok_or_else(|| {
                PolicyInputError::projection("target has no consuming instruction")
            })?;
            if !self.whole {
                return Ok((usize::from(id.segment), usize::from(id.local)));
            }
        }
        if self.whole {
            return Ok((0, requirement));
        }
        // Same explicit-clause precedence as effect_target_requirements.
        let mut remaining = requirement;
        let mut explicit = false;
        for (index, span) in self.spans.iter().enumerate() {
            let clauses = span
                .iter()
                .filter(|e| matches!(e, Effect::TargetClause { .. }))
                .count();
            if remaining < clauses {
                return Ok((index, remaining));
            }
            explicit |= clauses != 0;
            remaining -= clauses;
        }
        if !explicit && requirement == 0 {
            if let Some(index) = self
                .spans
                .iter()
                .position(|s| s.iter().any(Effect::reads_target))
            {
                return Ok((index, 0));
            }
        }
        Err(PolicyInputError::projection(
            "target has no consuming instruction",
        ))
    }

    pub fn prompt(&self, requirement: usize) -> Result<(Program, usize), PolicyInputError> {
        let (index, operand) = self.clause(requirement)?;
        Ok((program(&self.spans[index])?, operand))
    }

    /// The node's first program owns the selected effects. A trigger with an
    /// intervening condition carries them alongside its condition.
    pub fn binding(
        &self,
        requirement: usize,
        body: &Program,
    ) -> Result<(Span, usize), PolicyInputError> {
        let (index, operand) = self.clause(requirement)?;
        let effects: Vec<_> = self.spans.iter().flat_map(|span| span.iter()).collect();
        let selected = program(&effects)?;
        let base = if *body == selected {
            0
        } else {
            body.windows(selected.len())
                .rposition(|window| window == selected)
                .ok_or_else(|| {
                    PolicyInputError::projection("target is outside its source program")
                })?
        };
        let (start, end) = if self.whole {
            (base, base + selected.len())
        } else {
            // Flattened bullets share one pair of list delimiters.
            let mut start = base + 1;
            for span in &self.spans[..index] {
                start += program(span)?.len() - 2;
            }
            (start, start + program(&self.spans[index])?.len() - 2)
        };
        Ok((
            Span {
                text: 0,
                start,
                end,
            },
            operand,
        ))
    }
}

#[test]
fn whole_instruction_spans_reject_unbound_targets() {
    use crate::state::ability::{ObjectSelector, TargetSpec};
    let bound = BoundProgram::captured(
        vec![Effect::deal_damage(
            1,
            ObjectSelector::target(TargetSpec::any_target()),
        )]
        .into(),
        &[],
    )
    .unwrap();
    let text = Instructions::bound(&bound);
    assert_eq!(text.clause(0).unwrap(), (0, 0));
    assert!(text.clause(1).is_err());
}

#[test]
fn effect_execution_borrowed_abilities_bind_the_exiled_printing() {
    use crate::cards::content_pack::default_content_pack;
    use crate::cards::tokens::name_value;
    use crate::state::card::CardDefId;
    let ogre = default_content_pack().definition_id("Gray Ogre").unwrap();
    for (definition, reference) in [
        (ogre, (TokenKind::DefinitionRef as u16, ogre.0 as i32)),
        (CardDefId::ANONYMOUS, (TokenKind::Null as u16, 0)),
    ] {
        assert_eq!(
            effect_program(&[Effect::HaveAbilitiesOf { definition }]).unwrap(),
            [
                (
                    TokenKind::Variant as u16,
                    name_value("Effect::HaveAbilitiesOf")
                ),
                reference
            ],
        );
    }
}
