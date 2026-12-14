//! Public history cuts retain their captured boards, with no private player view.
#![allow(clippy::useless_conversion)]

use super::bindings::{map_agent_err, PyEnv, PyObservation};
use crate::agent::env::{PublicGroupError, PublicGroupSlice};
use pyo3::{
    exceptions::{PyRuntimeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};

/// Enable capture on an already reset scalar game, starting from its current board.
#[pyfunction]
fn _enable_public_facts(env: &PyEnv) -> PyResult<()> {
    env.inner
        .lock()
        .map_err(|_| PyRuntimeError::new_err("env lock poisoned"))?
        .enable_public_facts()
        .map_err(map_agent_err)
}

/// Read a cursor suffix with viewer-relative groups. To extend an open group,
/// read again from its first fact. The last observation is the current board.
#[pyfunction]
#[pyo3(signature = (env, viewer, since=0))]
fn _public_groups<'py>(
    py: Python<'py>,
    env: &PyEnv,
    viewer: usize,
    since: u32,
) -> PyResult<Bound<'py, PyDict>> {
    let env = env
        .inner
        .lock()
        .map_err(|_| PyRuntimeError::new_err("env lock poisoned"))?;
    let PublicGroupSlice {
        cursor,
        boards,
        lands_played,
        game_over,
        won,
        tail_closed,
        group_header,
        role_offsets,
        group_roles,
        pass_offsets,
        passes,
    } = env
        .public_groups(since, viewer)
        .map_err(|error| match error {
            PublicGroupError::EnvNotReset => {
                map_agent_err(crate::agent::action::AgentError("env must be reset".into()))
            }
            PublicGroupError::CaptureDisabled => map_agent_err(crate::agent::action::AgentError(
                "public facts are not enabled for this game".into(),
            )),
            PublicGroupError::InvalidViewer => PyValueError::new_err("viewer must be seat 0 or 1"),
            PublicGroupError::CursorPastEnd => {
                PyValueError::new_err("public fact cursor is past the end of the stream")
            }
        })?;
    drop(env);

    let columns = PyDict::new_bound(py);
    macro_rules! export_columns {
        ($($field:ident),+ $(,)?) => {
            $(columns.set_item(
                stringify!($field),
                group_header.iter().map(|header| header.$field).collect::<Vec<_>>(),
            )?;)+
        };
    }
    export_columns!(
        kind, actor, passers, first_step, last_step, turn, choice, amount, amount2, definition,
        first_fact, last_fact, board,
    );

    let mut objects = Vec::with_capacity(group_roles.len());
    let mut roles = Vec::with_capacity(group_roles.len());
    let mut ordinals = Vec::with_capacity(group_roles.len());
    for (object, role, ordinal) in group_roles {
        objects.push(object);
        roles.push(role);
        ordinals.push(ordinal);
    }
    let role_columns = PyDict::new_bound(py);
    role_columns.set_item("object", objects)?;
    role_columns.set_item("role", roles)?;
    role_columns.set_item("ordinal", ordinals)?;

    let (steps, seats): (Vec<_>, Vec<_>) = passes.into_iter().unzip();
    let pass_columns = PyDict::new_bound(py);
    pass_columns.set_item("step", steps)?;
    pass_columns.set_item("seat", seats)?;

    let result = PyDict::new_bound(py);
    result.set_item("cursor", cursor)?;
    result.set_item("game_over", game_over)?;
    result.set_item("won", won)?;
    result.set_item("tail_closed", tail_closed)?;
    result.set_item("lands_played", lands_played)?;
    result.set_item("group_header", columns)?;
    result.set_item("role_offsets", role_offsets)?;
    result.set_item("roles", role_columns)?;
    result.set_item("pass_offsets", pass_offsets)?;
    result.set_item("passes", pass_columns)?;
    let snapshots = PyList::empty_bound(py);
    for board in boards {
        snapshots.append(Py::new(py, PyObservation::from(board))?)?;
    }
    result.set_item("boards", snapshots)?;
    Ok(result)
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr(
        "_enable_public_facts",
        wrap_pyfunction!(_enable_public_facts, m)?,
    )?;
    m.setattr("_public_groups", wrap_pyfunction!(_public_groups, m)?)?;
    Ok(())
}
