//! Instructions selected at announcement. A segment is identified by its
//! position, even when the same bullet or splice is chosen several times.
use std::{borrow::Cow, sync::Arc};

use smallvec::SmallVec;

use crate::{
    ability::{
        clause_requirements, effect_target_clauses, segment_clauses, ContextMask, Effect,
        InlineTrigger, Program, TargetClauses, TargetRequirement,
    },
    card::{CardDefId, PrintedCharacteristics},
    walk::{Visitor, Walk},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, crate::walk::Walk)]
pub struct ClauseId {
    pub segment: u16,
    pub local: u16,
}

impl ClauseId {
    pub const fn new(segment: u16, local: u16) -> Self {
        Self { segment, local }
    }
    pub fn sibling(self, local: usize) -> Option<Self> {
        Some(Self::new(self.segment, local.try_into().ok()?))
    }
}

/// End of each segment in the v61 target list. Only needed when a saved
/// choice or suspended frame can span segments. Empty segments repeat an end.
/// Thin `Arc<SmallVec<...>>` keeps the inline option at one machine word (8B
/// vs 16B for `Option<Arc<[u32]>>`), keeping `EffectFrame` inside
/// `TrackedState`'s inline ceiling while keeping 2-4 segments in one heap alloc.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClauseLayout(Option<Arc<SmallVec<[u32; 4]>>>);

impl Walk for ClauseLayout {
    fn walk(&self, _: &mut dyn Visitor) {}
}

impl ClauseLayout {
    pub fn new(segments: &[BoundSegment]) -> Self {
        Self((segments.len() > 1).then(|| {
            let mut end = 0;
            Arc::new(
                segments
                    .iter()
                    .map(|segment| {
                        end += u32::from(segment.facts.clauses);
                        end
                    })
                    .collect(),
            )
        }))
    }

    pub fn flat(&self, id: ClauseId) -> Option<usize> {
        let Some(ends) = &self.0 else {
            return Some(usize::from(id.local));
        };
        let segment = usize::from(id.segment);
        let end = *ends.get(segment)?;
        let start = segment.checked_sub(1).map_or(0, |i| ends[i]);
        let flat = start + u32::from(id.local);
        (flat < end).then_some(flat as usize)
    }

    pub fn clause_id(&self, index: usize, single: u16) -> Option<ClauseId> {
        let Some(ends) = &self.0 else {
            return Some(ClauseId::new(single, index.try_into().ok()?));
        };
        let segment = ends.partition_point(|&end| end as usize <= index);
        ends.get(segment)?;
        let start = segment.checked_sub(1).map_or(0, |i| ends[i] as usize);
        Some(ClauseId::new(
            segment.try_into().ok()?,
            (index - start).try_into().ok()?,
        ))
    }

    pub fn has_multiple_targeted_segments(&self) -> bool {
        self.0
            .as_deref()
            .is_some_and(|ends| ends.windows(2).any(|w| w[0] > 0 && w[1] > w[0]))
    }

    pub fn requirement_bases(&self) -> Option<Vec<usize>> {
        if !self.has_multiple_targeted_segments() {
            return None;
        }
        let mut bases = Vec::new();
        for &end in self.0.as_deref()?.as_slice() {
            bases.resize(end as usize, bases.len());
        }
        Some(bases)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    Main,
    Mode(u16),
    Splice(CardDefId),
}

/// Cached for nonmodal printed spells and triggers. A selected bullet or edited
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
enum ProgramRef {
    Spell(Arc<PrintedCharacteristics>),
    // A checked slot fits next to the discriminant, keeping the shared
    // instruction reference at two machine words on 64-bit hosts.
    Activated(Arc<PrintedCharacteristics>, u32),
    Trigger(Arc<PrintedCharacteristics>, u32),
    Inline(Arc<InlineTrigger>),
    Effects(Arc<Program>),
}

impl ProgramRef {
    fn effects(&self, kind: SegmentKind) -> Option<&[Effect]> {
        match (self.program(), kind) {
            (Program::Modes(rule), SegmentKind::Mode(index)) => {
                rule.modes.get(usize::from(index)).map(Vec::as_slice)
            }
            (Program::Effects(effects), SegmentKind::Main | SegmentKind::Splice(_)) => {
                Some(effects)
            }
            _ => None,
        }
    }

    fn program(&self) -> &Program {
        match self {
            Self::Spell(face) => &face.spell_effects,
            Self::Activated(face, index) => &face.activated_abilities[*index as usize].effects,
            Self::Trigger(face, index) => &face.abilities[*index as usize].program,
            Self::Inline(trigger) => &trigger.body.program,
            Self::Effects(program) => program,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundSegment {
    kind: SegmentKind,
    source: ProgramRef,
    facts: SegmentFacts,
}

impl BoundSegment {
    pub fn kind(&self) -> SegmentKind {
        self.kind
    }

    pub fn effects(&self) -> &[Effect] {
        self.source.effects(self.kind).unwrap_or_default()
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

/// CR 601.2i. The v61 wire has one bit for cast-time predicates. The
/// compiler coalesces equal reads and rejects a second distinct predicate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct CastConditions(bool);

impl CastConditions {
    pub fn captured(held: bool) -> Self {
        Self(held)
    }

    pub fn met(self) -> bool {
        self.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoundProgram {
    pub cast_conditions: CastConditions,
    segments: SmallVec<[BoundSegment; 1]>,
}

impl BoundProgram {
    pub fn spell(
        face: &Arc<PrintedCharacteristics>,
        modes: &[usize],
        printed: Option<SegmentFacts>,
    ) -> Option<Self> {
        Self::select(ProgramRef::Spell(Arc::clone(face)), modes, printed)
    }

    pub fn splice(
        &mut self,
        id: CardDefId,
        face: &Arc<PrintedCharacteristics>,
        printed: Option<SegmentFacts>,
    ) -> Option<()> {
        self.append(
            ProgramRef::Spell(Arc::clone(face)),
            SegmentKind::Splice(id),
            printed,
        )
    }

    /// Capture the effective ability once. Each subsequent pick, including
    /// repeated modes, shares the first pick's immutable source.
    pub fn activation(
        face: &Arc<PrintedCharacteristics>,
        index: usize,
        effects: &Program,
        modes: &[usize],
    ) -> Option<Self> {
        if face
            .activated_abilities
            .get(index)
            .is_some_and(|a| &a.effects == effects)
        {
            Self::printed_activation(face, index, modes)
        } else {
            Self::captured(effects.clone(), modes)
        }
    }

    pub fn printed_activation(
        face: &Arc<PrintedCharacteristics>,
        index: usize,
        modes: &[usize],
    ) -> Option<Self> {
        face.activated_abilities.get(index)?;
        Self::select(
            ProgramRef::Activated(Arc::clone(face), index.try_into().ok()?),
            modes,
            None,
        )
    }

    pub fn printed_trigger(
        face: &Arc<PrintedCharacteristics>,
        index: usize,
        modes: &[usize],
        printed: Option<SegmentFacts>,
    ) -> Option<Self> {
        face.abilities.get(index)?;
        Self::select(
            ProgramRef::Trigger(Arc::clone(face), index.try_into().ok()?),
            modes,
            printed,
        )
    }

    pub fn inline_trigger(trigger: &Arc<InlineTrigger>, modes: &[usize]) -> Option<Self> {
        Self::select(ProgramRef::Inline(Arc::clone(trigger)), modes, None)
    }

    pub fn append_mode(&mut self, index: usize) -> Option<()> {
        let source = self.segments.first()?.source.clone();
        self.append(source, SegmentKind::Mode(index.try_into().ok()?), None)
    }

    pub fn captured(program: Program, modes: &[usize]) -> Option<Self> {
        Self::select(ProgramRef::Effects(Arc::new(program)), modes, None)
    }

    fn select(source: ProgramRef, modes: &[usize], printed: Option<SegmentFacts>) -> Option<Self> {
        let mut bound = Self::default();
        match source.program() {
            Program::Effects(_) => bound.append(source, SegmentKind::Main, printed)?,
            Program::Modes(_) => {
                for &index in modes {
                    bound.append(
                        source.clone(),
                        SegmentKind::Mode(index.try_into().ok()?),
                        None,
                    )?;
                }
            }
        }
        Some(bound)
    }

    fn append(
        &mut self,
        source: ProgramRef,
        kind: SegmentKind,
        printed: Option<SegmentFacts>,
    ) -> Option<()> {
        u16::try_from(self.segments.len()).ok()?;
        let effects = source.effects(kind)?;
        let facts = match printed {
            Some(facts) => facts,
            None => SegmentFacts::of(effects)?,
        };
        self.segments.push(BoundSegment {
            kind,
            source,
            facts,
        });
        Some(())
    }

    pub fn segments(&self) -> &[BoundSegment] {
        &self.segments
    }

    pub fn effects(&self) -> impl Iterator<Item = &Effect> {
        self.segments.iter().flat_map(BoundSegment::effects)
    }

    pub fn has_splice(&self) -> bool {
        matches!(
            self.segments.last().map(BoundSegment::kind),
            Some(SegmentKind::Splice(_))
        )
    }

    pub fn modes(&self) -> impl Iterator<Item = usize> + '_ {
        self.segments
            .iter()
            .map_while(|segment| match segment.kind {
                SegmentKind::Mode(i) => Some(usize::from(i)),
                _ => None,
            })
    }

    pub fn mode_count(&self) -> usize {
        self.modes().count()
    }

    pub fn chosen_modes(&self) -> SmallVec<[usize; 2]> {
        self.modes().collect()
    }

    pub fn context_reads(&self) -> ContextMask {
        self.segments
            .iter()
            .fold(ContextMask::NONE, |reads, s| reads | s.facts.reads)
    }

    pub fn clause_count(&self) -> usize {
        self.segments.iter().map(BoundSegment::clause_count).sum()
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
        segment_clauses(self.segments.iter().map(|s| {
            if s.facts.clauses == 0 {
                &[][..]
            } else {
                s.effects()
            }
        }))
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
        for mode in self.modes() {
            mode.walk(visitor);
        }
    }
}

#[test]
fn single_spell_is_inline() {
    let face = Arc::new(PrintedCharacteristics::default());
    let bound = BoundProgram::spell(&face, &[], None).unwrap();
    assert!(!bound.segments.spilled());
    assert!(std::mem::size_of::<BoundProgram>() <= 56);
    assert!(std::mem::size_of::<ClauseLayout>() <= 8);
    let fork = bound.clone();
    assert!(
        matches!(&fork.segments[0].source, ProgramRef::Spell(shared) if Arc::ptr_eq(&face, shared))
    );
}
