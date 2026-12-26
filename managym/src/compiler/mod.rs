//! Compile registered faces in place. Objects, tokens and digests all read
//! the same immutable programs. Only derived facts live beside them.

mod lower;

pub(crate) use lower::{analyze_face, lower};

use crate::state::ability::Condition;

#[derive(Clone)]
pub(crate) struct CompiledFace {
    pub(crate) as_cast: Option<Box<Condition>>,
    /// Includes inset spells, e.g. the Adventure on Fae of Wishes.
    #[cfg(any(feature = "python", test))]
    pub(crate) accesses_outside_game: bool,
}
