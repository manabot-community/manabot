use super::{
    observation::Observation,
    observation_encoder::{encode_rows, ObservationEncodeError, ObservationEncoderConfig},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    Integer(i64),
    Scalar(f32),
    /// One signed word occupying two columns in the dense checkpoint layout.
    Word(i32),
    /// Raw fact payload and the divisor for its logical numeric reading.
    Payload(i64, u8),
}

impl Cell {
    pub const ZERO: Self = Self::Integer(0);

    pub fn scalar(self) -> f32 {
        match self {
            Self::Integer(n) => n as f32,
            Self::Scalar(n) => n,
            Self::Payload(n, divisor) => n as f32 / f32::from(divisor),
            Self::Word(_) => unreachable!("words have a dedicated dense projection"),
        }
    }
}

pub trait RowWriter {
    fn write(
        &mut self,
        table: Table,
        seat: usize,
        slot: usize,
        row: &[Cell],
    ) -> Result<(), ObservationEncodeError>;
}

macro_rules! tables {
    ($($table:ident => $field:ident),*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Table { $($table,)* }

        impl Table {
            pub fn name(self) -> &'static str {
                match self { $(Self::$table => stringify!($field),)* }
            }
        }
    }
}
tables! {
    Relations => relations,
    Effects => effects,
    EffectDetails => effect_details,
    EffectMembers => effect_members,
    NameCandidates => name_candidates,
    Facts => facts,
    SemanticCards => semantic_cards,
    KnownHand => known_hand,
    KnownLibrary => known_library,
    Decklists => decklists,
    PlayerTurnState => player_turn_state,
    CardTurnState => card_turn_state,
    AgentPlayer => agent_player,
    OpponentPlayer => opponent_player,
    AgentCards => agent_cards,
    OpponentCards => opponent_cards,
    AgentPermanents => agent_permanents,
    OpponentPermanents => opponent_permanents,
    Stack => stack,
    Actions => actions,
    Events => events,
    DecisionRecords => decision_records,
    DecisionReferenceDetails => decision_reference_details,
    DecisionReferences => decision_references,
    DecisionMembers => decision_members,
    ActionFocus => action_focus
}

pub(crate) fn write_dense_row(row: &[Cell], target: &mut [f32]) {
    let mut i = 0;
    while i < row.len() {
        match row[i] {
            Cell::Word(n) => {
                target[i] = (n as u32 >> 16) as f32;
                target[i + 1] = (n as u32 & 65535) as f32;
                i += 2;
            }
            cell => {
                target[i] = cell.scalar();
                i += 1;
            }
        }
    }
}

/// One observation's rows by table and seat. Each row is in its dense column
/// reading: a signed word fills its high and low columns, a payload reads as
/// its scaled value. Only live rows are present; there is no padding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputRows {
    tables: BTreeMap<&'static str, [Vec<Vec<f32>>; 2]>,
}

impl InputRows {
    pub fn read(
        obs: &Observation,
        config: &ObservationEncoderConfig,
    ) -> Result<Self, ObservationEncodeError> {
        let mut rows = Self::default();
        encode_rows(obs, config, &mut rows)?;
        Ok(rows)
    }

    /// The rows of `table` for `seat` (0 for tables without a seat axis).
    pub fn seat(&self, table: &str, seat: usize) -> &[Vec<f32>] {
        self.tables.get(table).map_or(&[], |seats| &seats[seat])
    }

    /// Every row of `table`, seat 0 first.
    pub fn rows(&self, table: &str) -> Vec<&[f32]> {
        (0..2)
            .flat_map(|seat| self.seat(table, seat))
            .map(Vec::as_slice)
            .collect()
    }

    /// The `slot`th row of `table` across seats.
    pub fn row(&self, table: &str, slot: usize) -> &[f32] {
        self.rows(table)[slot]
    }

    /// Every cell of `table` in row order.
    pub fn cells(&self, table: &str) -> Vec<f32> {
        self.rows(table).concat()
    }

    pub fn count(&self, table: &str) -> usize {
        self.rows(table).len()
    }
}

impl RowWriter for InputRows {
    fn write(
        &mut self,
        table: Table,
        seat: usize,
        slot: usize,
        row: &[Cell],
    ) -> Result<(), ObservationEncodeError> {
        let rows = &mut self.tables.entry(table.name()).or_default()[seat];
        debug_assert_eq!(slot, rows.len());
        let mut dense = vec![0.0; row.len()];
        write_dense_row(row, &mut dense);
        rows.push(dense);
        Ok(())
    }
}
