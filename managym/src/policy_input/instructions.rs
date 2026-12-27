//! The source spans of the effective spell or ability. Each selected bullet
//! owns its local operands, including repeated picks of the same mode.
use super::{program, PolicyInputError, Program, Span};
use crate::cards::tokens::TokenKind;
use crate::state::{
    ability::{ContextMask, Effect},
    bound_program::{BoundProgram, ClauseId, SegmentKind},
    stack_object::StackObject,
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
    bound: &'a BoundProgram,
}

impl<'a> Instructions<'a> {
    pub fn whole(bound: &'a BoundProgram, effects: Cow<'a, [Effect]>) -> Self {
        Self {
            spans: vec![effects],
            whole: true,
            bound,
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
            bound,
        }
    }

    pub fn stack(item: &'a StackObject) -> Self {
        let bound = item.bound();
        if matches!(item, StackObject::ActivatedAbility(_)) {
            // Stacked activations use one span, including modal activations.
            Self::whole(bound, bound.displayed())
        } else {
            Self::bound(bound)
        }
    }

    /// Whether the selected instructions read `read`, from the face the
    /// policy input already resolved (a pending copy's original may have left).
    pub fn reads(&self, read: ContextMask) -> bool {
        self.bound.context_reads().reads(read)
    }

    pub fn cursor(&self, index: usize) -> Result<ClauseId, PolicyInputError> {
        self.bound
            .clause_id(index)
            .ok_or_else(|| PolicyInputError::projection("unbound target cursor"))
    }

    fn clause(&self, id: ClauseId) -> Result<(usize, usize), PolicyInputError> {
        let flat = self
            .bound
            .flat(id)
            .ok_or_else(|| PolicyInputError::projection("target has no consuming instruction"))?;
        Ok(if self.whole {
            (0, flat)
        } else {
            (usize::from(id.segment), usize::from(id.local))
        })
    }

    pub fn prompt(&self, requirement: ClauseId) -> Result<(Program, usize), PolicyInputError> {
        let (index, operand) = self.clause(requirement)?;
        Ok((program(&self.spans[index])?, operand))
    }

    /// The node's first program owns the selected effects. A trigger with an
    /// intervening condition carries them alongside its condition.
    pub fn binding(
        &self,
        requirement: ClauseId,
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
fn modal_trigger_binds_each_inferred_target_to_its_own_bullet() {
    use crate::state::ability::{
        Condition, InlineTrigger, Modes, ObjectSelector, TargetSpec, TriggerCarrier,
    };
    let bullet = |amount| {
        vec![Effect::deal_damage(
            amount,
            ObjectSelector::target(TargetSpec::player()),
        )]
    };
    let mut trigger = InlineTrigger::new(
        TriggerCarrier::Delayed,
        Modes {
            modes: vec![bullet(1), bullet(2)],
            ..Default::default()
        },
    );
    trigger.body.intervening_if = Some(Condition::Always);
    let trigger = std::sync::Arc::new(trigger);
    let bound = BoundProgram::inline_trigger(&trigger, &[0, 1]).unwrap();
    let body = program(&trigger.rule().shown(Some(&bound))).unwrap();
    let text = Instructions::bound(&bound);
    for i in 0..2 {
        let (span, operand) = text.binding(ClauseId::new(i, 0), &body).unwrap();
        let tokens = program(&bullet(i as i32 + 1)).unwrap();
        assert_eq!(&body[span.start..span.end], &tokens[1..tokens.len() - 1]);
        assert_eq!(operand, 0);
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
    assert_eq!(text.clause(ClauseId::default()).unwrap(), (0, 0));
    assert!(text.clause(ClauseId::new(1, 0)).is_err());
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
