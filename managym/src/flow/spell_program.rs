//! A cast spell keeps its face. Only its instructions and targets grow (CR 702.47).
use std::borrow::Cow;

use crate::{
    cards::content_pack::default_content_pack,
    state::{
        ability::{Effect, TargetClauses, TargetRequirement},
        card::PrintedCharacteristics,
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

    pub(crate) fn instructions(&self) -> impl Iterator<Item = &Effect> + use<'_, 'a, 'b> {
        self.face.spell_effects.in_modes(self.modes).chain(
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
            clauses.extend(face.target_clauses());
        }
        clauses
    }

    pub(crate) fn requirements(&self) -> Cow<'a, [TargetRequirement]> {
        let mut requirements = self.face.target_requirements_for_modes(self.modes);
        for face in self.appended() {
            requirements
                .to_mut()
                .extend(face.target_requirements().into_owned());
        }
        requirements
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
