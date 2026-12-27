//! CR 601.2, 702.47. Bind the announced bullets and revealed splices in
//! order. Candidate searches borrow the same text without retaining Arcs.
use std::sync::Arc;

use crate::{
    cards::content_pack::default_content_pack,
    state::{
        ability::{segment_clauses, Program, TargetClauses},
        bound_program::BoundProgram,
        card::{CardDefId, PrintedCharacteristics},
        stack_object::AnnouncedCosts,
    },
};

pub(crate) fn bind_spell(
    id: CardDefId,
    face: &Arc<PrintedCharacteristics>,
    modes: &[usize],
    costs: &AnnouncedCosts,
) -> Option<BoundProgram> {
    let pack = default_content_pack();
    let facts =
        |id, face: &PrintedCharacteristics| pack.compiled(id, face).and_then(|row| row.spell);
    let mut bound = BoundProgram::spell(face, modes, facts(id, face))?;
    for (id, _) in costs.spliced() {
        let face = &pack.definition(id)?.printed;
        bound.splice(id, face, facts(id, face))?;
    }
    Some(bound)
}

pub(super) fn candidate_clauses<'a>(
    face: &'a PrintedCharacteristics,
    modes: &[usize],
    costs: &AnnouncedCosts,
) -> TargetClauses<'a> {
    let splices = costs.spliced().filter_map(|(id, _)| {
        match &default_content_pack().definition(id)?.printed.spell_effects {
            Program::Effects(effects) => Some(effects.as_slice()),
            Program::Modes(_) => None,
        }
    });
    match &face.spell_effects {
        Program::Effects(effects) => {
            segment_clauses(std::iter::once(effects.as_slice()).chain(splices))
        }
        Program::Modes(rule) => segment_clauses(rule.selected_modes(modes).chain(splices)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        ability::{ContextMask, Effect, EffectValue, Modes},
        bound_program::{ClauseId, SegmentKind},
        stack_object::AnnouncedCost,
    };

    #[test]
    fn spell_context_includes_selected_and_spliced_instructions() {
        let pack = default_content_pack();
        let id = pack.definition_id("Lightning Bolt").unwrap();
        let mut face = pack.definition(id).unwrap().printed.clone();
        let mut costs = AnnouncedCosts::NONE;
        let bolt = bind_spell(id, &face, &[], &costs).unwrap();
        assert_eq!(bolt.context_reads(), ContextMask::SOURCE_OBJECT);
        assert_eq!(bolt.segments()[0].clause_count(), 1);
        Arc::make_mut(&mut face).spell_effects = Modes {
            modes: vec![
                vec![Effect::draw_cards(EffectValue::X)],
                vec![Effect::CopyTriggeringObject],
            ],
            ..Default::default()
        }
        .into();
        let draw = bind_spell(id, &face, &[0], &costs).unwrap();
        assert_eq!(draw.context_reads(), ContextMask::ANNOUNCED_X);
        assert_eq!(draw.clause_id(0), None);
        costs.record(AnnouncedCost::Splice {
            card: id,
            revealed: None,
        });
        assert_eq!(
            bind_spell(id, &face, &[1], &costs).unwrap().context_reads(),
            ContextMask::TRIGGERING_OBJECT | ContextMask::SOURCE_OBJECT
        );
    }

    #[test]
    fn clause_identity_follows_position_even_for_repeated_segments() {
        let pack = default_content_pack();
        let bind = |name, modes: &[usize], costs: &AnnouncedCosts| {
            let id = pack.definition_id(name).unwrap();
            bind_spell(id, &pack.definition(id).unwrap().printed, modes, costs).unwrap()
        };
        let command = bind("Quandrix Command", &[0, 3], &AnnouncedCosts::NONE);
        let mut breach = bind("Through the Breach", &[], &AnnouncedCosts::NONE);
        let card = pack.definition_id("Goryo's Vengeance").unwrap();
        for _ in 0..2 {
            breach
                .splice(card, &pack.definition(card).unwrap().printed, None)
                .unwrap();
        }
        assert_eq!(breach.segments()[1].kind(), SegmentKind::Splice(card));
        assert_eq!(breach.segments()[2].kind(), SegmentKind::Splice(card));
        let check = |program: &BoundProgram, expected: &[(u16, u16)]| {
            assert_eq!(program.clauses().len(), expected.len());
            for (flat, &(segment, local)) in expected.iter().enumerate() {
                let id = ClauseId { segment, local };
                assert_eq!(program.clauses()[flat].id, id);
                assert_eq!(program.clause_id(flat), Some(id));
                assert_eq!(program.flat(id), Some(flat));
            }
            assert_eq!(program.clause_id(expected.len()), None);
            assert_eq!(
                program.flat(ClauseId {
                    segment: 0,
                    local: 1
                }),
                None
            );
            assert_eq!(
                program.flat(ClauseId {
                    segment: 3,
                    local: 0
                }),
                None
            );
        };
        check(&command, &[(0, 0), (1, 0), (1, 1)]);
        check(&breach, &[(1, 0), (2, 0)]);
    }
}
