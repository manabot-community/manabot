//! Scalar adapter over the same decision selector used by VectorEnv.
// PyO3's generated wrappers trigger the same false positive as the other bindings.
#![allow(clippy::useless_conversion)]

use crate::{
    agent::{heuristic::Heuristic, observation::Observation},
    decision_view::DecisionView,
    python::bindings::PyObservation,
};
use pyo3::{exceptions::PyValueError, prelude::*};

#[pyclass(name = "Heuristic")]
pub struct PyHeuristic {
    inner: Heuristic,
    max_actions: Option<usize>,
}
#[pymethods]
impl PyHeuristic {
    #[new]
    #[pyo3(signature = (max_actions=None))]
    fn new(max_actions: Option<usize>) -> PyResult<Self> {
        if max_actions == Some(0) {
            return Err(PyValueError::new_err(
                "heuristic max_actions must be positive",
            ));
        }
        Ok(Self {
            inner: Heuristic::default(),
            max_actions,
        })
    }
    fn select_action(&mut self, observation: &PyObservation) -> PyResult<usize> {
        let raw: Observation = observation.clone().into();
        DecisionView::try_from(raw)
            .and_then(|view| self.inner.select_action(&view, self.max_actions))
            .map_err(|e| PyValueError::new_err(e.0))
    }
    fn reset(&mut self) {
        self.inner.reset();
    }
}
