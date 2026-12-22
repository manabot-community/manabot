//! A cast spell keeps its face. Only its instructions and targets grow (CR 702.47).
use std::borrow::Cow;

use crate::{
    cards::content_pack::default_content_pack,
    state::{
        ability::{
            Effect, ObjectSelector, PlayerSelector, TargetClauses, TargetRelation,
            TargetRequirement,
        },
        card::PrintedCharacteristics,
        stack_object::AnnouncedCosts,
        walk::{Visitor, Walk},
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

    /// Instruction scopes with the target clause each begins at, in
    /// resolution order. A scope numbers its clauses from zero; the spell's
    /// targets are split between scopes at these offsets. A later chosen mode
    /// that names an earlier clause runs in its own scope (CR 700.2), and each
    /// spliced text runs in its own (CR 702.47).
    pub(super) fn scopes(&self) -> Vec<(usize, Vec<Effect>)> {
        let mut scopes = Vec::new();
        let mut end = 0;
        match self.face.spell_effects.modes() {
            Some(modes) if self.modes.len() > 1 => {
                let chosen = modes.scopes(self.modes);
                if chosen
                    .iter()
                    .skip(1)
                    .any(|(before, effects)| *before > 0 && names_clause(effects))
                {
                    scopes.extend(
                        chosen
                            .iter()
                            .map(|(before, effects)| (*before, effects.to_vec())),
                    );
                } else {
                    scopes.push((0, self.main_effects()));
                }
                end = self.face.target_clauses_for_modes(self.modes).len();
            }
            _ => {
                scopes.push((0, self.main_effects()));
                end += self.face.target_clauses_for_modes(self.modes).len();
            }
        }
        for face in self.appended() {
            scopes.push((end, face.spell_effects_for_modes(&[])));
            end += face.target_clauses().len();
        }
        scopes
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

    /// The text to display for each independently numbered part: every chosen
    /// mode on its own (CR 700.2), since modes number their clauses from zero,
    /// otherwise the whole spell.
    pub(crate) fn described(&self) -> Vec<Vec<Effect>> {
        match self.face.spell_effects.modes() {
            Some(modes) if self.modes.len() > 1 && self.costs.spliced().next().is_none() => modes
                .scopes(self.modes)
                .into_iter()
                .map(|(_, effects)| effects.to_vec())
                .collect(),
            _ => vec![self.effects()],
        }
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

/// Whether instructions read a target clause by number or relation.
fn names_clause(effects: &[Effect]) -> bool {
    struct Names(bool);
    impl Visitor for Names {
        fn node(&mut self, node: &dyn std::any::Any) {
            if let Some(selector) = node.downcast_ref::<ObjectSelector>() {
                self.0 |= matches!(selector, ObjectSelector::ClauseTarget(_));
            } else if let Some(selector) = node.downcast_ref::<PlayerSelector>() {
                self.0 |= matches!(selector, PlayerSelector::TargetClause(_));
            } else if let Some(relation) = node.downcast_ref::<TargetRelation>() {
                self.0 |= relation.shift(1) != *relation;
            }
        }
    }
    let mut names = Names(false);
    effects.iter().for_each(|effect| effect.walk(&mut names));
    names.0
}
