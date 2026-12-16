//! Private Pitfight seam for Academy: presets, one-build admission, setup and
//! the terminal result. Registered with `setattr`, so nothing reaches `__all__`.
// PyO3's generated wrappers trigger the same false positive as the other bindings.
#![allow(clippy::useless_conversion)]

use pyo3::{exceptions::PyValueError, prelude::*};

use crate::{
    pitfight::{self, Fight, FightResult, SeatBuild},
    python::bindings::PyEnv,
};
use managym_engine::deck_bindings::PyPlayerConfig;

fn parse<T: serde::de::DeserializeOwned>(raw: &str) -> PyResult<T> {
    serde_json::from_str(raw).map_err(|error| PyValueError::new_err(error.to_string()))
}

fn dump(value: &impl serde::Serialize) -> PyResult<String> {
    serde_json::to_string(value).map_err(|error| PyValueError::new_err(error.to_string()))
}

/// Seats and the native format JSON for one Fight, seat 0 first.
#[pyfunction]
fn _pitfight_format(fight_json: &str) -> PyResult<(Vec<PyPlayerConfig>, String)> {
    let setup = parse::<Fight>(fight_json)?
        .setup()
        .map_err(|error| PyValueError::new_err(error.0))?;
    let format = setup
        .format
        .as_deref()
        .ok_or_else(|| PyValueError::new_err("Pitfight setup carries no format"))?;
    Ok((
        setup
            .players
            .iter()
            .cloned()
            .map(PyPlayerConfig::from)
            .collect(),
        dump(format)?,
    ))
}

/// Check one seat's build for a stage; raises `ValueError` with the native reason.
#[pyfunction]
fn _pitfight_admit(build_json: &str, stage: u8) -> PyResult<()> {
    parse::<SeatBuild>(build_json)?
        .admit(stage)
        .map_err(|error| PyValueError::new_err(error.0))
}

/// The terminal result JSON, or `None` before the end or outside Pitfight.
#[pyfunction]
fn _pitfight_result(env: &PyEnv) -> PyResult<Option<String>> {
    let env = env
        .inner
        .lock()
        .map_err(|_| PyValueError::new_err("env lock poisoned"))?;
    FightResult::read(&env)
        .map(|result| dump(&result))
        .transpose()
}

#[pyfunction]
fn _pitfight_pool() -> Vec<&'static str> {
    pitfight::pool_names().to_vec()
}

/// Preset Fights as `[[name, fight], ...]` JSON, in menu order.
#[pyfunction]
fn _pitfight_presets() -> PyResult<String> {
    let presets: Vec<_> = pitfight::PRESETS
        .iter()
        .filter_map(|&name| Some((name, pitfight::preset(name)?)))
        .collect();
    dump(&presets)
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("_pitfight_format", wrap_pyfunction!(_pitfight_format, m)?)?;
    m.setattr("_pitfight_admit", wrap_pyfunction!(_pitfight_admit, m)?)?;
    m.setattr("_pitfight_result", wrap_pyfunction!(_pitfight_result, m)?)?;
    m.setattr("_pitfight_pool", wrap_pyfunction!(_pitfight_pool, m)?)?;
    m.setattr("_pitfight_presets", wrap_pyfunction!(_pitfight_presets, m)?)?;
    Ok(())
}
