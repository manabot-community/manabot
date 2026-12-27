//! Compile registered faces in place. Objects, tokens and digests all read
//! the same immutable programs. Only derived facts live beside them.

mod deps;
pub(crate) mod facts;
mod lower;

pub(crate) use deps::{
    analyze_face, face_history, history, history_children, spent_mana_read, CatalogQueries,
};
pub(crate) use facts::{FactMask, StateReads};
pub(crate) use lower::lower;

use crate::state::ability::{Condition, ContextMask};

/// A read's owner determines when it becomes fixed. Only cast-completion
/// predicates need storage beyond the normal announcement, trigger context
/// and resolved continuous-effect records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EvaluationTime {
    Announcement,
    CastCompleted,
    TriggerOccurrence,
    ResolutionStart,
    Continuous,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CaptureSpec {
    pub(crate) time: EvaluationTime,
    pub(crate) condition: Condition,
}

#[derive(Clone)]
pub(crate) struct CompiledTrigger {
    pub(crate) reads: ContextMask,
    pub(crate) segment: Option<crate::state::bound_program::SegmentFacts>,
}

#[derive(Clone)]
pub(crate) struct CompiledFace {
    /// Modal spells depend on the bullets chosen at cast time.
    pub(crate) spell: Option<crate::state::bound_program::SegmentFacts>,
    /// Before mode selection, in printed ability slot order.
    pub(crate) triggers: Box<[CompiledTrigger]>,
    pub(crate) history: crate::flow::history_reads::HistoryMask,
    pub(crate) spent: Option<SpentManaRead>,
    pub(crate) payment: Option<crate::flow::mana::PaymentProfileBuilder>,
    pub(crate) board: crate::flow::statics::BoardFeatures,
    pub(crate) references: Box<[deps::Reference]>,
    pub(crate) captures: Box<[CaptureSpec]>,
    /// Includes inset spells, e.g. the Adventure on Fae of Wishes.
    #[cfg(any(feature = "python", test))]
    pub(crate) accesses_outside_game: bool,
}

/// A present read with neither flag counts only the amount spent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpentManaRead {
    pub(crate) colors: bool,
    pub(crate) sources: bool,
}
