//! A cast spell keeps its face. Only its instructions and targets grow (CR 702.47).
use std::borrow::Cow;

use crate::{
    cards::content_pack::default_content_pack,
    state::{
        ability::{clause_requirements, ContextMask, Effect, TargetClauses, TargetRequirement},
        card::{CardDefId, PrintedCharacteristics},
        stack_object::AnnouncedCosts,
    },
};

pub(crate) struct SpellProgram<'a, 'b> {
    face: &'a PrintedCharacteristics,
    modes: &'b [usize],
    costs: &'b AnnouncedCosts,
}

impl<'a, 'b> SpellProgram<'a, 'b> {
    pub(crate) fn new(
        face: &'a PrintedCharacteristics,
        modes: &'b [usize],
        costs: &'b AnnouncedCosts,
    ) -> Self {
        Self { face, modes, costs }
    }

    fn appended(
        &self,
    ) -> impl DoubleEndedIterator<Item = &'static PrintedCharacteristics> + use<'_, 'a, 'b> {
        self.costs.spliced().filter_map(|(id, _)| {
            let definition = default_content_pack().definition(id);
            debug_assert!(definition.is_some(), "splice must name a catalog face");
            definition.map(|d| d.printed.as_ref())
        })
    }

    pub(crate) fn context_reads(&self, id: CardDefId) -> ContextMask {
        let main = default_content_pack()
            .compiled(id, self.face)
            .and_then(|compiled| compiled.spell)
            .unwrap_or_else(|| ContextMask::effects(self.face.spell_effects.in_modes(self.modes)));
        main | ContextMask::effects(
            self.appended()
                .flat_map(|face| face.spell_effects.in_modes(&[])),
        )
    }

    /// Bullet-local `ClauseTarget` bases of the chosen modes.
    pub(super) fn requirement_bases(&self) -> Option<Box<[usize]>> {
        self.face
            .spell_effects
            .modes()?
            .requirement_bases(self.modes)
    }

    pub(super) fn main_effects(&self) -> Vec<Effect> {
        self.face.spell_effects_for_modes(self.modes)
    }

    /// Work backwards so each segment can take its suffix of the target
    /// answers. Optional and multi-target clauses can have zero or many slots.
    pub(super) fn resolution_suffixes(
        &self,
    ) -> impl Iterator<Item = (usize, Vec<Effect>)> + use<'_, 'a, 'b> {
        let mut offset = None;
        self.appended().rev().map(move |face| {
            let end = offset.get_or_insert_with(|| self.clauses().len());
            *end -= face.target_clauses().len();
            (*end, face.spell_effects_for_modes(&[]))
        })
    }

    pub(super) fn clauses(&self) -> TargetClauses<'a> {
        let mut clauses = self.face.target_clauses_for_modes(self.modes);
        for face in self.appended() {
            let before = clauses.len();
            clauses.extend(face.target_clauses().into_iter().map(|c| c.after(before)));
        }
        clauses
    }

    pub(crate) fn requirements(&self) -> Cow<'a, [TargetRequirement]> {
        clause_requirements(self.clauses())
    }

    /// Make implicit targets explicit before flattening for display. Otherwise
    /// two independent "target creature" instructions infer one shared target.
    pub(crate) fn effects(&self) -> Vec<Effect> {
        if self.costs.spliced().next().is_none() {
            return self.main_effects();
        }
        self.segments().flatten().collect()
    }

    pub(crate) fn segments(&self) -> impl Iterator<Item = Vec<Effect>> + '_ {
        std::iter::once((self.face, self.modes))
            .chain(self.appended().map(|face| (face, &[][..])))
            .map(|(face, modes)| {
                let effects = face.spell_effects_for_modes(modes);
                match face.target_clauses_for_modes(modes).as_slice() {
                    [clause] if clause.explicit().is_none() => vec![Effect::TargetClause {
                        requirement: Box::new(clause.to_requirement()),
                        effects,
                    }],
                    _ => effects,
                }
            })
    }
}

#[test]
fn spell_context_includes_selected_and_spliced_instructions() {
    use crate::state::{
        ability::{EffectValue, Modes},
        stack_object::AnnouncedCost,
    };
    let pack = default_content_pack();
    let id = pack.definition_id("Lightning Bolt").unwrap();
    let face = &pack.definition(id).unwrap().printed;
    let costs = AnnouncedCosts::NONE;
    assert_eq!(
        SpellProgram::new(face, &[], &costs).context_reads(id),
        ContextMask::SOURCE_OBJECT
    );

    let mut edited = (**face).clone();
    edited.spell_effects = Modes {
        modes: vec![
            vec![Effect::draw_cards(EffectValue::X)],
            vec![Effect::CopyTriggeringObject],
        ],
        ..Default::default()
    }
    .into();
    assert_eq!(
        SpellProgram::new(&edited, &[0], &costs).context_reads(id),
        ContextMask::ANNOUNCED_X
    );
    let mut spliced = costs;
    spliced.record(AnnouncedCost::Splice {
        card: id,
        revealed: None,
    });
    assert_eq!(
        SpellProgram::new(&edited, &[1], &spliced).context_reads(id),
        ContextMask::TRIGGERING_OBJECT | ContextMask::SOURCE_OBJECT
    );
}
