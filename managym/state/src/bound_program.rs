//! Instructions selected at announcement. A segment is identified by its
//! position, even when the same bullet or splice is chosen several times.
use std::{borrow::Cow, sync::Arc};

use smallvec::SmallVec;

use crate::{
    ability::{
        clause_requirements, effect_target_clauses, ContextMask, Effect, Program, TargetClauses,
        TargetRequirement,
    },
    card::{CardDefId, PrintedCharacteristics},
    walk::{Visitor, Walk},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClauseId {
    pub segment: u16,
    pub local: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    Main,
    Mode(u16),
    Splice(CardDefId),
}

/// Cached for unconditional printed spells. A selected bullet or edited
/// face computes these facts only when bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentFacts {
    clauses: u16,
    reads: ContextMask,
}

impl SegmentFacts {
    pub fn of(effects: &[Effect]) -> Option<Self> {
        Some(Self {
            clauses: effect_target_clauses(effects).len().try_into().ok()?,
            reads: ContextMask::effects(effects),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundSegment {
    kind: SegmentKind,
    face: Arc<PrintedCharacteristics>,
    facts: SegmentFacts,
}

impl BoundSegment {
    pub fn kind(&self) -> SegmentKind {
        self.kind
    }

    pub fn effects(&self) -> &[Effect] {
        match (&self.face.spell_effects, self.kind) {
            (Program::Effects(effects), _) => effects,
            (Program::Modes(modes), SegmentKind::Mode(index)) => &modes.modes[usize::from(index)],
            _ => &[],
        }
    }

    pub fn clause_count(&self) -> usize {
        self.facts.clauses.into()
    }

    /// Independent spliced texts must not merge two inferred targets into
    /// a single "that target" when flattened for display.
    pub fn displayed(&self, spliced: bool) -> Cow<'_, [Effect]> {
        let effects = self.effects();
        if spliced && self.facts.clauses == 1 {
            if let [clause] = effect_target_clauses(effects).as_slice() {
                if clause.explicit().is_none() {
                    return Cow::Owned(vec![Effect::TargetClause {
                        requirement: Box::new(clause.to_requirement()),
                        effects: effects.to_vec(),
                    }]);
                }
            }
        }
        Cow::Borrowed(effects)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoundProgram {
    segments: SmallVec<[BoundSegment; 1]>,
}

impl BoundProgram {
    pub fn spell(
        face: &Arc<PrintedCharacteristics>,
        modes: &[usize],
        printed: Option<SegmentFacts>,
    ) -> Option<Self> {
        let mut bound = Self::default();
        match &face.spell_effects {
            Program::Effects(_) => bound.append_spell(face, SegmentKind::Main, printed)?,
            Program::Modes(rule) => {
                for &index in modes {
                    let facts = SegmentFacts::of(rule.modes.get(index)?)?;
                    bound.append_spell(
                        face,
                        SegmentKind::Mode(index.try_into().ok()?),
                        Some(facts),
                    )?;
                }
            }
        }
        Some(bound)
    }

    pub fn splice(
        &mut self,
        id: CardDefId,
        face: &Arc<PrintedCharacteristics>,
        printed: Option<SegmentFacts>,
    ) -> Option<()> {
        self.append_spell(face, SegmentKind::Splice(id), printed)
    }

    fn append_spell(
        &mut self,
        face: &Arc<PrintedCharacteristics>,
        kind: SegmentKind,
        printed: Option<SegmentFacts>,
    ) -> Option<()> {
        u16::try_from(self.segments.len()).ok()?;
        let facts = match (printed, &face.spell_effects) {
            (Some(facts), _) => facts,
            (None, Program::Effects(effects)) => SegmentFacts::of(effects)?,
            (None, Program::Modes(_)) => return None,
        };
        self.segments.push(BoundSegment {
            kind,
            face: Arc::clone(face),
            facts,
        });
        Some(())
    }

    pub fn segments(&self) -> &[BoundSegment] {
        &self.segments
    }

    pub fn has_splice(&self) -> bool {
        matches!(
            self.segments.last().map(BoundSegment::kind),
            Some(SegmentKind::Splice(_))
        )
    }

    pub fn mode_count(&self) -> usize {
        self.segments
            .iter()
            .take_while(|s| matches!(s.kind, SegmentKind::Mode(_)))
            .count()
    }

    pub fn chosen_modes(&self) -> SmallVec<[usize; 2]> {
        self.segments
            .iter()
            .filter_map(|segment| match segment.kind {
                SegmentKind::Mode(i) => Some(usize::from(i)),
                _ => None,
            })
            .collect()
    }

    pub fn context_reads(&self) -> ContextMask {
        self.segments
            .iter()
            .fold(ContextMask::NONE, |reads, s| reads | s.facts.reads)
    }

    pub fn clause_id(&self, mut flat: usize) -> Option<ClauseId> {
        for (segment, s) in self.segments.iter().enumerate() {
            if flat < s.clause_count() {
                return Some(ClauseId {
                    segment: segment.try_into().ok()?,
                    local: flat.try_into().ok()?,
                });
            }
            flat -= s.clause_count();
        }
        None
    }

    pub fn flat(&self, id: ClauseId) -> Option<usize> {
        let index = usize::from(id.segment);
        let segment = self.segments.get(index)?;
        (id.local < segment.facts.clauses).then(|| {
            self.segments[..index]
                .iter()
                .map(BoundSegment::clause_count)
                .sum::<usize>()
                + usize::from(id.local)
        })
    }

    pub fn clauses(&self) -> TargetClauses<'_> {
        let mut clauses = TargetClauses::new();
        for segment in &self.segments {
            if segment.facts.clauses != 0 {
                let before = clauses.len();
                clauses.extend(
                    effect_target_clauses(segment.effects())
                        .into_iter()
                        .map(|c| c.after(before)),
                );
            }
        }
        clauses
    }

    pub fn requirements(&self) -> Cow<'_, [TargetRequirement]> {
        clause_requirements(self.clauses())
    }

    pub fn displayed(&self) -> Cow<'_, [Effect]> {
        let spliced = self.has_splice();
        match self.segments.as_slice() {
            [] => Cow::Borrowed(&[]),
            [only] => only.displayed(spliced),
            segments => {
                let mut effects =
                    Vec::with_capacity(segments.iter().map(|s| s.effects().len()).sum());
                for segment in segments {
                    match segment.displayed(spliced) {
                        Cow::Owned(body) => effects.extend(body),
                        Cow::Borrowed(body) => effects.extend_from_slice(body),
                    }
                }
                Cow::Owned(effects)
            }
        }
    }
}

// Only the announcement is part of the wire representation. Walking the
// referenced face would visit every unselected mode and unrelated ability.
impl Walk for BoundProgram {
    fn walk(&self, visitor: &mut dyn Visitor) {
        self.chosen_modes().walk(visitor);
    }
}

#[test]
fn single_spell_is_inline() {
    let face = Arc::new(PrintedCharacteristics::default());
    let bound = BoundProgram::spell(&face, &[], None).unwrap();
    assert!(!bound.segments.spilled());
    assert!(std::mem::size_of::<BoundProgram>() <= 56);
    let fork = bound.clone();
    assert!(Arc::ptr_eq(&face, &fork.segments[0].face));
}
