#![allow(clippy::useless_conversion)]
#![allow(unexpected_cfgs)]

use std::{
    slice,
    sync::Arc,
    time::{Duration, Instant},
};

use pyo3::{
    buffer::{Element, PyBuffer},
    exceptions::{PyRuntimeError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyAny, PyDict, PyModule},
};

use crate::{
    agent::{
        action::AgentError,
        env::{Env, HandSnapshot},
        player_policy::PlayerPolicy,
        rollout_pool::RolloutPool,
        vector_env::{ObservationRead, SlotLoad, SlotLoadError, SlotLoadResult, VectorEnv},
    },
    infra::profiler::InfoDict,
    python::{
        bindings::{map_agent_err, map_determinize_err, map_policy_read_error, PyObservation},
        convert::{info_dict_to_pydict, require_numpy_array},
        snapshot_bindings::{PyGameSnapshot, PyRestoreOptions, PySnapshotMetadata},
    },
    state::{deck::Deck, player::PlayerConfig},
};

type PyResetResult = (PyObservation, PyObject);
type PyStepResult = (PyObservation, f64, bool, bool, PyObject);
type PyClosedDeckWorlds = (usize, usize, Vec<PyGameSnapshot>);

struct StepStateBuffers {
    shape: Vec<usize>,
    rewards: Py<PyAny>,
    terminated: Py<PyAny>,
    truncated: Py<PyAny>,
}

#[pyclass(name = "VectorEnv")]
pub struct PyVectorEnv {
    inner: VectorEnv,
    num_envs: usize,
    outcomes: Option<StepStateBuffers>,
    last_info: Vec<InfoDict>,
    stepping: Duration,
    encoding: Duration,
}

#[pyclass(name = "SlotLoad", frozen)]
#[derive(Clone)]
struct PySlotLoad(SlotLoad);

#[pymethods]
impl PySlotLoad {
    #[getter]
    fn slot(&self) -> usize {
        self.0.slot()
    }

    fn with_slot(&self, slot: usize) -> Self {
        Self(self.0.with_slot(slot))
    }

    /// A fresh game using the setup already configured for this slot.
    #[getter]
    fn uses_slot_setup(&self) -> bool {
        matches!(self.0, SlotLoad::Fresh(_, None, ..))
    }

    /// Detached replay authority for a recording wrapper, including the intervention.
    #[getter]
    fn branch_root(&self) -> Option<(PyGameSnapshot, PyRestoreOptions)> {
        match &self.0 {
            SlotLoad::Fresh(..) => None,
            SlotLoad::Snapshot(_, source, options) => Some((
                PyGameSnapshot(source.clone()),
                PyRestoreOptions(options.clone()),
            )),
        }
    }

    #[staticmethod]
    #[pyo3(signature = (slot, player_configs=None, *, seed=None, player_policies=None))]
    fn fresh(
        slot: usize,
        player_configs: Option<Bound<'_, PyAny>>,
        seed: Option<u64>,
        player_policies: Option<Vec<String>>,
    ) -> PyResult<Self> {
        let setup = player_configs
            .as_ref()
            .map(super::bindings::game_setup)
            .transpose()?;
        let policies = player_policies.map(parse_policy_pair).transpose()?;
        Ok(Self(SlotLoad::Fresh(slot, setup, seed, policies)))
    }

    #[staticmethod]
    #[pyo3(signature = (slot, snapshot, options=None))]
    fn snapshot(
        slot: usize,
        snapshot: &PyGameSnapshot,
        options: Option<&PyRestoreOptions>,
    ) -> Self {
        Self(SlotLoad::Snapshot(
            slot,
            snapshot.0.clone(),
            options.map(|o| o.0.clone()).unwrap_or_default(),
        ))
    }
}

#[pymethods]
impl PyVectorEnv {
    #[cfg(feature = "benchmark")]
    fn _benchmark_allocations_start(&self) {
        crate::allocator::start();
    }

    #[cfg(feature = "benchmark")]
    fn _benchmark_allocations_stop(&self) -> (u64, u64) {
        crate::allocator::stop()
    }

    #[new]
    #[pyo3(signature = (num_envs, seed=0, skip_trivial=true, seed_stride=None, *, player_policies=None, decision_memory_include_own=false, decision_memory=false, decision_events=false, threads=1))]
    fn new(
        num_envs: usize,
        seed: u64,
        skip_trivial: bool,
        seed_stride: Option<u64>,
        player_policies: Option<Vec<String>>,
        decision_memory_include_own: bool,
        decision_memory: bool,
        decision_events: bool,
        threads: i64,
    ) -> PyResult<Self> {
        let policies = parse_player_policies(player_policies)?;
        let mut inner = VectorEnv::new(num_envs, seed, skip_trivial, policies)
            .with_threads(usize::try_from(threads).unwrap_or(0))
            .map_err(|err| PyValueError::new_err(err.to_string()))?
            .with_decision_memory(decision_memory)
            .with_decision_memory_include_own(decision_memory_include_own);
        if decision_events {
            inner.enable_decision_events();
        }
        if let Some(stride) = seed_stride {
            inner = inner.with_seed_stride(stride).map_err(map_agent_err)?;
        }

        Ok(Self {
            inner,
            num_envs,
            outcomes: None,
            last_info: Vec::new(),
            stepping: Duration::ZERO,
            encoding: Duration::ZERO,
        })
    }

    fn reset_all(
        &mut self,
        py: Python<'_>,
        player_configs: Bound<'_, PyAny>,
    ) -> PyResult<Vec<PyResetResult>> {
        let configs = super::bindings::game_setup(&player_configs)?;
        let results = py
            .allow_threads(|| self.inner.reset_all(configs))
            .map_err(map_agent_err)?;
        self.last_info = results.iter().map(|(_, info)| info.clone()).collect();

        Ok(results
            .into_iter()
            .map(|(obs, info)| {
                let py_dict = info_dict_to_pydict(py, &info);
                (PyObservation::from(obs), py_dict.into_any().unbind())
            })
            .collect())
    }

    fn step(&mut self, py: Python<'_>, actions: Vec<i64>) -> PyResult<Vec<PyStepResult>> {
        let results = py
            .allow_threads(|| self.inner.step(&actions))
            .map_err(map_agent_err)?;
        self.last_info = results.iter().map(|result| result.info.clone()).collect();

        Ok(results
            .into_iter()
            .map(|result| {
                let py_dict = info_dict_to_pydict(py, &result.info);
                (
                    PyObservation::from(result.obs),
                    result.reward,
                    result.terminated,
                    result.truncated,
                    py_dict.into_any().unbind(),
                )
            })
            .collect())
    }

    /// Register outcome buffers for a caller that reads each decision separately.
    fn set_step_outcomes(&mut self, state: Bound<'_, PyDict>) -> PyResult<()> {
        if state.len() != 3 {
            return Err(PyValueError::new_err("expected three step outcome buffers"));
        }
        let outcomes = read_step_state(&state, &[self.num_envs])?;
        if self.inner.slot_ranges().partitions() > 1 {
            validate_disjoint_buffers(&state)?;
        }
        self.outcomes = Some(outcomes);
        Ok(())
    }

    #[pyo3(signature = (active, capacity, action_overflow, card_frames=false))]
    fn _policy_inputs(
        &mut self,
        py: Python<'_>,
        active: Vec<bool>,
        capacity: usize,
        action_overflow: &str,
        card_frames: bool,
    ) -> PyResult<(crate::PackedInputsHandle, Vec<(usize, String, String)>)> {
        if capacity == 0 {
            return Err(PyValueError::new_err(
                "policy action capacity must be positive",
            ));
        }
        let overflow = action_overflow.parse().map_err(PyValueError::new_err)?;
        let started = Instant::now();
        let (batch, errors) = py
            .allow_threads(|| {
                let inputs = self
                    .inner
                    .policy_inputs(&active, capacity, overflow, card_frames)?;
                let mut errors = Vec::new();
                let batch = crate::PackedInputs::from_inputs(inputs.iter().enumerate().filter_map(
                    |(slot, result)| match result.as_ref()? {
                        Ok(input) => Some(input),
                        Err(error) => {
                            errors.push((slot, error.site(), error.to_string()));
                            None
                        }
                    },
                ));
                Ok((batch, errors))
            })
            .map_err(map_policy_read_error)?;
        self.encoding += started.elapsed();
        Ok((batch.into(), errors))
    }

    #[pyo3(signature = (players, capacity, action_overflow, card_frames=false))]
    fn _policy_inputs_for_players(
        &mut self,
        py: Python<'_>,
        players: Vec<Option<usize>>,
        capacity: usize,
        action_overflow: &str,
        card_frames: bool,
    ) -> PyResult<(
        Vec<ObservationRead>,
        crate::PackedInputsHandle,
        Vec<(usize, String, String)>,
    )> {
        if capacity == 0 {
            return Err(PyValueError::new_err(
                "policy action capacity must be positive",
            ));
        }
        let overflow = action_overflow.parse().map_err(PyValueError::new_err)?;
        let started = Instant::now();
        let (reads, batch, errors) = py
            .allow_threads(|| {
                let (reads, inputs) = self.inner.policy_inputs_for_players(
                    &players,
                    capacity,
                    overflow,
                    card_frames,
                )?;
                let mut errors = Vec::new();
                let batch = crate::PackedInputs::from_inputs(inputs.iter().enumerate().filter_map(
                    |(slot, result)| match result.as_ref()? {
                        Ok(input) => Some(input),
                        Err(error) => {
                            errors.push((slot, error.site(), error.to_string()));
                            None
                        }
                    },
                ));
                Ok((reads, batch, errors))
            })
            .map_err(map_policy_read_error)?;
        self.encoding += started.elapsed();
        Ok((reads, batch.into(), errors))
    }

    /// Scenario harness only; does not change deck admission or future resets.
    fn scenario_naming_vocabulary_into_buffers(&mut self, py: Python<'_>) -> PyResult<()> {
        self.run_into_buffers(py, |inner, buffers| {
            inner.scenario_naming_vocabulary_into(|index, _| {
                buffers.write(index, 0.0, false, false)
            })?;
            Ok(vec![InfoDict::new(); inner.len()])
        })
    }

    fn reset_all_into_buffers(
        &mut self,
        py: Python<'_>,
        player_configs: Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let configs = super::bindings::game_setup(&player_configs)?;
        self.run_into_buffers(py, move |inner, buffers| {
            inner.reset_with_writer(
                vec![configs; inner.len()],
                None,
                None,
                false,
                |slot, _, terminal| buffers.write(slot, 0.0, terminal, false),
            )
        })
    }

    #[pyo3(signature = (player_configs, *, seeds=None, player_policies=None, isolated=false))]
    fn reset_each_into_buffers(
        &mut self,
        py: Python<'_>,
        player_configs: Vec<Bound<'_, PyAny>>,
        seeds: Option<Vec<u64>>,
        player_policies: Option<Vec<Vec<String>>>,
        isolated: bool,
    ) -> PyResult<()> {
        let configs = player_configs
            .into_iter()
            .map(|row| super::bindings::game_setup(&row))
            .collect::<PyResult<Vec<_>>>()?;
        let policies = player_policies
            .map(|pairs| {
                pairs
                    .into_iter()
                    .map(parse_policy_pair)
                    .collect::<PyResult<Vec<_>>>()
            })
            .transpose()?;
        self.run_into_buffers(py, move |inner, buffers| {
            inner.reset_with_writer(configs, seeds, policies, isolated, |slot, _, terminal| {
                buffers.write(slot, 0.0, terminal, false)
            })
        })
    }

    fn next_fresh_seeds(&self) -> Vec<u64> {
        self.inner.next_fresh_seeds().to_vec()
    }

    fn snapshot_slots(
        &mut self,
        py: Python<'_>,
        mask: Vec<bool>,
    ) -> PyResult<Vec<Option<PyGameSnapshot>>> {
        let inner = &mut self.inner;
        py.allow_threads(move || {
            inner.read_slots_parallel(&mask, |env| env.snapshot().map(Arc::new))
        })
        .map(|rows| {
            rows.into_iter()
                .map(|row| row.map(PyGameSnapshot))
                .collect()
        })
        .map_err(map_agent_err)
    }

    fn _sample_closed_deck_worlds(
        &mut self,
        py: Python<'_>,
        requests: Vec<(usize, Deck, u64, Vec<u64>)>,
    ) -> PyResult<Vec<Option<PyClosedDeckWorlds>>> {
        let rows = py
            .allow_threads(|| self.inner.sample_closed_deck_worlds(&requests))
            .map_err(map_agent_err)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                row.map(|worlds| {
                    (
                        worlds.viewer,
                        worlds.offer_count,
                        worlds.snapshots.into_iter().map(PyGameSnapshot).collect(),
                    )
                })
            })
            .collect())
    }

    fn slot_metadata(
        &mut self,
        py: Python<'_>,
        mask: Vec<bool>,
    ) -> PyResult<Vec<Option<PySnapshotMetadata>>> {
        let inner = &mut self.inner;
        py.allow_threads(move || inner.read_slots_parallel(&mask, Env::snapshot_metadata))
            .map(|rows| {
                rows.into_iter()
                    .map(|row| row.map(PySnapshotMetadata))
                    .collect()
            })
            .map_err(map_agent_err)
    }

    #[pyo3(signature = (requests, *, isolated=false))]
    fn load_slots_into_buffers(
        &mut self,
        py: Python<'_>,
        requests: Vec<PySlotLoad>,
        isolated: bool,
    ) -> PyResult<Vec<SlotLoadResult>> {
        self.load_slots(py, requests, isolated, |_| Ok(()))
    }

    /// Replace branch states without publishing opening rows or outcomes.
    /// The next masked step publishes the frontier and its outcomes.
    fn _load_slots_unencoded(&mut self, py: Python<'_>, requests: Vec<PySlotLoad>) -> PyResult<()> {
        if self.outcomes.is_none() {
            return Err(unregistered_outcomes());
        }
        let started = Instant::now();
        let requests: Vec<_> = requests.into_iter().map(|request| request.0).collect();
        py.allow_threads(|| self.inner.load_rollout_slots(&requests))
            .map_err(map_slot_load_error)?;
        self.stepping += started.elapsed();
        Ok(())
    }

    #[cfg(debug_assertions)]
    /// Exercise rejection between staged writes in the development extension.
    fn _reject_staged_slot_load(
        &mut self,
        py: Python<'_>,
        requests: Vec<PySlotLoad>,
    ) -> PyResult<Vec<SlotLoadResult>> {
        self.load_slots(py, requests, false, |staged| {
            if staged == 1 {
                return Err(PyRuntimeError::new_err("slot output staging rejected"));
            }
            Ok(())
        })
    }

    #[pyo3(signature = (actions, active=None))]
    fn step_into_buffers(
        &mut self,
        py: Python<'_>,
        actions: Vec<i64>,
        active: Option<Vec<bool>>,
    ) -> PyResult<()> {
        self.step_buffered(py, actions, active, false)
    }

    /// Per-env `skip_trivial` collapse counters for the current games.
    /// Each counter resets when its env's game resets.
    fn skip_trivial_counts(&self) -> Vec<usize> {
        self.inner.skip_trivial_counts()
    }

    /// Per-env index of the player holding the current decision (-1 if no
    /// decision is pending).
    fn current_agent_indices(&self) -> Vec<i64> {
        self.inner.current_agent_indices()
    }

    fn winner_indices(&self) -> Vec<i64> {
        self.inner.winner_indices()
    }

    /// Own-turn, phase-segment and game-turn counters in requested slot order.
    fn _acting_player_clocks(&self, slots: Vec<usize>) -> PyResult<Vec<[i64; 3]>> {
        self.inner
            .acting_player_clocks(&slots)
            .map_err(map_agent_err)
    }

    fn set_uniform_roster(&mut self, roster: Vec<PlayerConfig>) -> PyResult<()> {
        self.inner.set_uniform_roster(roster).map_err(map_agent_err)
    }

    #[pyo3(signature = (decks, distinct=true, *, group_sizes=None, group_weights=None, same_group_prob=0.0))]
    fn set_training_decks(
        &mut self,
        decks: Vec<PlayerConfig>,
        distinct: bool,
        group_sizes: Option<Vec<usize>>,
        group_weights: Option<Vec<f64>>,
        same_group_prob: f64,
    ) -> PyResult<()> {
        self.inner
            .set_training_decks_with_groups(
                decks,
                distinct,
                group_sizes.as_deref().unwrap_or_default(),
                group_weights.as_deref().unwrap_or_default(),
                same_group_prob,
            )
            .map_err(map_agent_err)
    }

    fn set_group_weights(&mut self, weights: Vec<f64>) -> PyResult<()> {
        self.inner
            .set_group_weights(&weights)
            .map_err(map_agent_err)
    }

    #[pyo3(signature = (decks, distinct=true, *, group_sizes=None, group_weights=None, same_group_prob=0.0, group_families=None, same_family_prob=0.0, weight_profiles=None, slot_profiles=None, swap_odd_slots=false))]
    #[allow(clippy::too_many_arguments)]
    fn _set_training_decks_with_profiles(
        &mut self,
        decks: Vec<PlayerConfig>,
        distinct: bool,
        group_sizes: Option<Vec<usize>>,
        group_weights: Option<Vec<f64>>,
        same_group_prob: f64,
        group_families: Option<Vec<usize>>,
        same_family_prob: f64,
        weight_profiles: Option<Vec<Vec<f64>>>,
        slot_profiles: Option<Vec<(usize, usize)>>,
        swap_odd_slots: bool,
    ) -> PyResult<()> {
        self.inner
            .set_training_decks_with_profiles(
                decks,
                distinct,
                group_sizes.as_deref().unwrap_or_default(),
                group_weights.as_deref().unwrap_or_default(),
                same_group_prob,
                group_families.as_deref().unwrap_or_default(),
                same_family_prob,
                weight_profiles.as_deref().unwrap_or_default(),
                slot_profiles.as_deref().unwrap_or_default(),
                swap_odd_slots,
            )
            .map_err(map_agent_err)
    }

    fn _set_slot_weight_profiles(&mut self, slot_profiles: Vec<(usize, usize)>) -> PyResult<()> {
        self.inner
            .set_slot_weight_profiles(&slot_profiles)
            .map_err(map_agent_err)
    }

    fn current_player_configs(&self, py: Python<'_>) -> PyResult<Vec<PyObject>> {
        self.inner
            .current_player_configs()
            .into_iter()
            .zip(self.inner.current_decklists())
            .zip(self.inner.current_mana_floats())
            .zip(self.inner.current_mana_payment())
            .map(|(((players, disclosure), taps), payment)| {
                super::bindings::python_game_setup(py, players, disclosure, taps, payment)
            })
            .collect()
    }

    /// Each game's native policies, in seat order.
    fn current_player_policies(&self) -> Vec<(String, String)> {
        self.inner
            .current_player_policies()
            .into_iter()
            .map(|[a, b]| (a.to_string(), b.to_string()))
            .collect()
    }

    fn current_matchup_indices(&self) -> Vec<(usize, usize)> {
        self.inner.current_matchup_indices()
    }

    fn enable_profiler(&mut self) {
        self.inner.enable_profiler();
    }

    fn disable_profiler(&mut self) {
        self.inner.disable_profiler();
    }

    #[getter]
    fn profiler_enabled(&self) -> bool {
        self.inner.profiler_enabled()
    }

    fn record_games(&mut self, active: Vec<bool>) -> PyResult<()> {
        self.inner.record_games(&active).map_err(map_agent_err)
    }

    #[pyo3(signature = (active=None))]
    fn state_digests(&self, active: Option<Vec<bool>>) -> PyResult<Vec<Option<String>>> {
        self.inner
            .state_digests(active.as_deref())
            .map_err(map_agent_err)
    }

    fn current_game_seeds(&self) -> Vec<u64> {
        self.inner.current_game_seeds()
    }

    fn _decision_memory_cursors(&self) -> PyResult<Vec<[[u64; 5]; 2]>> {
        self.inner.decision_memory_cursors().map_err(map_agent_err)
    }

    fn current_game_generations(&self) -> Vec<u64> {
        self.inner.current_game_generations()
    }

    fn hand_snapshots(&self, players: Vec<usize>) -> PyResult<Vec<HandSnapshot>> {
        self.inner.hand_snapshots(&players).map_err(map_agent_err)
    }

    fn current_action_summaries(&self) -> Vec<(usize, String)> {
        self.inner.current_action_summaries()
    }

    #[pyo3(signature = (active=None))]
    fn semantic_decision_frames_json(
        &self,
        active: Option<Vec<bool>>,
    ) -> PyResult<Vec<Option<String>>> {
        self.inner
            .semantic_decision_frames_json(active.as_deref())
            .map_err(map_agent_err)
    }

    fn step_isolated_into_buffers(
        &mut self,
        py: Python<'_>,
        actions: Vec<i64>,
        active: Vec<bool>,
    ) -> PyResult<()> {
        self.step_buffered(py, actions, Some(active), true)
    }

    fn reset_seeds_into_buffers(&mut self, py: Python<'_>, seeds: Vec<u64>) -> PyResult<()> {
        self.run_into_buffers(py, move |inner, buffers| {
            inner.reset_seeds_into(seeds, |slot, _, reward, done, cut| {
                buffers.write(slot, reward, done, cut)
            })
        })
    }

    fn enable_statistics(&mut self) -> PyResult<()> {
        self.inner.enable_statistics().map_err(map_agent_err)
    }

    fn statistics(&self, py: Python<'_>) -> PyResult<PyObject> {
        super::bindings::statistics_object(py, &self.inner.statistics(), "summaries")
    }

    fn take_statistics(&mut self, py: Python<'_>) -> PyResult<PyObject> {
        super::bindings::statistics_object(py, &self.inner.take_statistics(), "summaries")
    }

    fn enable_exposure_capture(&mut self) -> PyResult<()> {
        self.inner.enable_exposure_capture().map_err(map_agent_err)
    }

    fn take_exposure(&mut self) -> Vec<Vec<String>> {
        self.inner.take_exposure()
    }

    fn decision_observations(&self, active: Vec<bool>) -> PyResult<Vec<Option<PyObservation>>> {
        self.inner
            .decision_observations(&active)
            .map(|rows| {
                rows.into_iter()
                    .map(|row| row.map(PyObservation::from))
                    .collect()
            })
            .map_err(map_agent_err)
    }

    #[pyo3(signature = (active=None))]
    fn current_exposure(&self, active: Option<Vec<bool>>) -> PyResult<Vec<String>> {
        self.inner
            .selected_exposure(active.as_deref())
            .map_err(map_agent_err)
    }

    fn get_last_info(&self, py: Python<'_>) -> Vec<PyObject> {
        self.last_info
            .iter()
            .map(|info| info_dict_to_pydict(py, info).into_any().unbind())
            .collect()
    }

    /// Cumulative seconds in buffered gameplay and explicit policy input reads.
    fn buffered_call_timings(&self) -> (f64, f64) {
        (self.stepping.as_secs_f64(), self.encoding.as_secs_f64())
    }
}

fn read_step_state(buffers: &Bound<'_, PyDict>, shape: &[usize]) -> PyResult<StepStateBuffers> {
    Ok(StepStateBuffers {
        shape: shape.to_vec(),
        rewards: require_numpy_array(buffers, "rewards", shape, "float64")?.unbind(),
        terminated: require_numpy_array(buffers, "terminated", shape, "uint8")?.unbind(),
        truncated: require_numpy_array(buffers, "truncated", shape, "uint8")?.unbind(),
    })
}

/// Threaded writers may enter different fields and slots concurrently.
fn validate_disjoint_buffers(buffers: &Bound<'_, PyDict>) -> PyResult<()> {
    fn extent<T: Element>(array: &Bound<'_, PyAny>) -> PyResult<(usize, usize)> {
        let buffer = PyBuffer::<T>::get_bound(array)?;
        let start = buffer.buf_ptr() as usize;
        Ok((start, start + buffer.len_bytes()))
    }

    let mut ranges = Vec::with_capacity(buffers.len());
    for (key, array) in buffers.iter() {
        let name = key.extract::<String>()?;
        let (start, end) = match name.as_str() {
            "terminated" | "truncated" => extent::<u8>(&array)?,
            "rewards" => extent::<f64>(&array)?,
            _ => return Err(PyValueError::new_err("unexpected outcome buffer")),
        };
        if start != end {
            ranges.push((start, end, name));
        }
    }
    ranges.sort_unstable_by_key(|(start, _, _)| *start);
    for pair in ranges.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err(PyValueError::new_err(format!(
                "buffers '{}' and '{}' overlap",
                pair[0].2, pair[1].2
            )));
        }
    }
    Ok(())
}

fn unregistered_outcomes() -> PyErr {
    PyRuntimeError::new_err("set_step_outcomes() must be called first")
}

fn map_slot_load_error(error: SlotLoadError) -> PyErr {
    match error {
        SlotLoadError::Write(error) => map_agent_err(error),
        SlotLoadError::Restore(error) => map_determinize_err(error),
    }
}

impl PyVectorEnv {
    fn load_slots(
        &mut self,
        py: Python<'_>,
        requests: Vec<PySlotLoad>,
        isolated: bool,
        check_output: impl Fn(usize) -> PyResult<()> + Send,
    ) -> PyResult<Vec<SlotLoadResult>> {
        let requests: Vec<_> = requests.into_iter().map(|request| request.0).collect();
        let state = self.outcomes.as_ref().ok_or_else(unregistered_outcomes)?;
        let started = Instant::now();
        let inner = &mut self.inner;
        let loaded = with_step_outcomes(py, state, |outcomes| {
            let (loaded, staged) = py.allow_threads(move || {
                inner.load_slots_staged(
                    &requests,
                    isolated,
                    |index, result| {
                        check_output(index)?;
                        outcomes
                            .stage(result.slot, 0.0, result.terminal, false)
                            .map_err(map_agent_err)
                    },
                    map_slot_load_error,
                )
            })?;
            for outcome in staged {
                outcome.publish();
            }
            Ok(loaded)
        });
        self.stepping += started.elapsed();
        let loaded = loaded?;
        self.last_info.resize_with(self.num_envs, InfoDict::new);
        Ok(loaded
            .into_iter()
            .map(|(result, info)| {
                self.last_info[result.slot] = info;
                result
            })
            .collect())
    }

    fn step_buffered(
        &mut self,
        py: Python<'_>,
        actions: Vec<i64>,
        active: Option<Vec<bool>>,
        isolated: bool,
    ) -> PyResult<()> {
        if active
            .as_ref()
            .is_some_and(|mask| mask.len() != self.num_envs)
        {
            return Err(map_agent_err(AgentError(
                "active mask length must match environments".into(),
            )));
        }
        self.run_into_buffers(py, move |inner, buffers| {
            // Failed and inactive slots must not retain an earlier terminal flag.
            if let Some(mask) = &active {
                for (slot, &enabled) in mask.iter().enumerate() {
                    if isolated || !enabled {
                        buffers.write(slot, 0.0, false, false)?;
                    }
                }
            }
            inner.step_outcomes(
                &actions,
                active.as_deref(),
                isolated,
                |slot, reward, done, cut| buffers.write(slot, reward, done, cut),
            )
        })
    }

    fn run_into_buffers(
        &mut self,
        py: Python<'_>,
        run: impl FnOnce(&mut VectorEnv, StepOutcomeWriter) -> Result<Vec<InfoDict>, AgentError> + Send,
    ) -> PyResult<()> {
        let inner = &mut self.inner;
        let state = self.outcomes.as_ref().ok_or_else(unregistered_outcomes)?;
        let started = Instant::now();
        let result = with_step_outcomes(py, state, |outcomes| {
            py.allow_threads(|| run(inner, outcomes))
                .map_err(map_agent_err)
        });
        self.stepping += started.elapsed();
        self.last_info = result?;
        Ok(())
    }
}

/// Simulations for one search decision, in (world, action, rollout) order.
#[pyclass(name = "RolloutPool")]
pub struct PyRolloutPool {
    inner: RolloutPool,
}

impl PyRolloutPool {
    pub fn from_inner(inner: RolloutPool) -> Self {
        Self { inner }
    }
}

#[pymethods]
impl PyRolloutPool {
    #[getter]
    fn num_slots(&self) -> usize {
        self.inner.num_slots()
    }

    #[getter]
    fn num_actions(&self) -> usize {
        self.inner.num_actions()
    }

    #[getter]
    fn active_count(&self) -> usize {
        self.inner.active_count()
    }

    /// Index of the deciding player the pool scores for.
    #[getter]
    fn hero_index(&self) -> usize {
        self.inner.hero_index()
    }

    /// Acting player index per slot (-1 for slots no longer active). The
    /// encoded observation of an active slot is from this player's
    /// perspective — value-at-leaf scoring flips V for non-hero actors.
    fn acting_players(&self) -> Vec<i64> {
        self.inner.acting_players()
    }

    /// Root action index per slot (layout is (world, action, rollout)).
    fn root_actions(&self) -> Vec<usize> {
        self.inner.root_actions()
    }

    fn _policy_inputs(
        &mut self,
        py: Python<'_>,
        capacity: usize,
        action_overflow: &str,
        card_frames: bool,
    ) -> PyResult<(Vec<usize>, crate::PackedInputsHandle)> {
        let overflow = action_overflow.parse().map_err(PyValueError::new_err)?;
        let (slots, inputs) = py
            .allow_threads(move || self.inner.policy_inputs(capacity, overflow, card_frames))
            .map_err(map_policy_read_error)?;
        Ok((slots, inputs.into()))
    }

    fn _step(&mut self, py: Python<'_>, actions: Vec<i64>) -> PyResult<()> {
        py.allow_threads(|| self.inner.step(&actions).map_err(map_agent_err))
    }

    /// Finish all still-active slots with engine-side random play to
    /// terminal (hybrid rollouts). Returns the number of slots finished.
    fn finish_random(&mut self, py: Python<'_>) -> PyResult<usize> {
        let inner = &mut self.inner;
        py.allow_threads(|| inner.finish_random().map_err(map_agent_err))
    }

    /// (scores, simulations, cap_hits) — mean playout score per root action.
    fn scores(&self) -> (Vec<f64>, u64, u64) {
        self.inner.scores()
    }
}

pub fn register_vector_env_bindings(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyVectorEnv>()?;
    m.add_class::<PySlotLoad>()?;
    m.add_class::<SlotLoadResult>()?;
    m.add_class::<PyRolloutPool>()
}

pub(crate) fn parse_player_policies(values: Option<Vec<String>>) -> PyResult<[PlayerPolicy; 2]> {
    let Some(values) = values else {
        return Ok([PlayerPolicy::Agent; 2]);
    };
    parse_policy_pair(values)
}

fn parse_policy_pair(values: Vec<String>) -> PyResult<[PlayerPolicy; 2]> {
    let [a, b]: [String; 2] = values
        .try_into()
        .map_err(|_| PyValueError::new_err("player_policies requires exactly two seats"))?;
    let parse = |name: String| {
        name.parse()
            .map_err(|error: AgentError| PyValueError::new_err(error.0))
    };
    Ok([parse(a)?, parse(b)?])
}

fn mutable_slice_from_buffer<'py, T: Element>(
    py: Python<'py>,
    buffer: &'py PyBuffer<T>,
    key: &'static str,
) -> PyResult<&'py mut [T]> {
    let cells = buffer.as_mut_slice(py).ok_or_else(|| {
        PyValueError::new_err(format!("buffer '{key}' must be writable and C-contiguous"))
    })?;
    let ptr = cells.as_ptr() as *mut T;
    let len = cells.len();
    // SAFETY: `as_mut_slice` guarantees writable C-contiguous storage for `T`.
    Ok(unsafe { slice::from_raw_parts_mut(ptr, len) })
}

fn typed_numpy_buffer<'py, T: Element>(
    py: Python<'py>,
    array: &'py Py<PyAny>,
    key: &'static str,
) -> PyResult<PyBuffer<T>> {
    PyBuffer::<T>::get_bound(array.bind(py))
        .map_err(|err| PyTypeError::new_err(format!("invalid buffer '{key}': {err}")))
}

fn send_slice_from_buffer<'py, T: Element>(
    py: Python<'py>,
    buffer: &'py PyBuffer<T>,
    key: &'static str,
) -> PyResult<SendSlice<T>> {
    let data = mutable_slice_from_buffer(py, buffer, key)?;
    Ok(SendSlice::from_mut_slice(data, key))
}

#[derive(Clone, Copy)]
struct SendSlice<T> {
    ptr: *mut T,
    len: usize,
    field: &'static str,
}

// SAFETY: SendSlice wraps a raw pointer into a Python-owned numpy buffer.
// The GIL is released before use (py.allow_threads), and each env index
// writes to disjoint rows, so no aliasing occurs.
unsafe impl<T> Send for SendSlice<T> {}
unsafe impl<T> Sync for SendSlice<T> {}

impl<T> SendSlice<T> {
    fn from_mut_slice(data: &mut [T], field: &'static str) -> Self {
        Self {
            ptr: data.as_mut_ptr(),
            len: data.len(),
            field,
        }
    }

    fn element_ptr(&self, index: usize) -> Result<*mut T, AgentError> {
        if index >= self.len {
            return Err(AgentError(format!(
                "index {index} for '{}' out of bounds (total={})",
                self.field, self.len
            )));
        }
        // SAFETY: bounds are checked above.
        Ok(unsafe { self.ptr.add(index) })
    }
}

struct StepOutcomeWriter {
    rewards: SendSlice<f64>,
    terminated: SendSlice<u8>,
    truncated: SendSlice<u8>,
}

struct StepOutcomeWrite {
    reward_ptr: *mut f64,
    terminated_ptr: *mut u8,
    truncated_ptr: *mut u8,
    reward: f64,
    terminated: bool,
    truncated: bool,
}

// SAFETY: The checked destinations point into the buffers held by
// with_step_outcomes, and different slots use disjoint destinations.
unsafe impl Send for StepOutcomeWrite {}

impl StepOutcomeWriter {
    fn stage(
        &self,
        slot: usize,
        reward: f64,
        terminated: bool,
        truncated: bool,
    ) -> Result<StepOutcomeWrite, AgentError> {
        Ok(StepOutcomeWrite {
            reward_ptr: self.rewards.element_ptr(slot)?,
            terminated_ptr: self.terminated.element_ptr(slot)?,
            truncated_ptr: self.truncated.element_ptr(slot)?,
            reward,
            terminated,
            truncated,
        })
    }
}

impl StepOutcomeWrite {
    fn publish(self) {
        // SAFETY: the checked destinations are still held by with_step_outcomes.
        unsafe {
            *self.reward_ptr = self.reward;
            *self.terminated_ptr = self.terminated as u8;
            *self.truncated_ptr = self.truncated as u8;
        }
    }
}

impl StepOutcomeWriter {
    fn write(
        &self,
        slot: usize,
        reward: f64,
        terminated: bool,
        truncated: bool,
    ) -> Result<(), AgentError> {
        self.stage(slot, reward, terminated, truncated)?.publish();
        Ok(())
    }
}

fn with_step_outcomes<R>(
    py: Python<'_>,
    step_state: &StepStateBuffers,
    run: impl FnOnce(StepOutcomeWriter) -> PyResult<R>,
) -> PyResult<R> {
    let rewards_buffer = typed_numpy_buffer::<f64>(py, &step_state.rewards, "rewards")?;
    let terminated_buffer = typed_numpy_buffer::<u8>(py, &step_state.terminated, "terminated")?;
    let truncated_buffer = typed_numpy_buffer::<u8>(py, &step_state.truncated, "truncated")?;
    for (key, shape) in [
        ("rewards", rewards_buffer.shape()),
        ("terminated", terminated_buffer.shape()),
        ("truncated", truncated_buffer.shape()),
    ] {
        if shape != step_state.shape {
            return Err(PyValueError::new_err(format!(
                "{key} shape changed after registration: expected {:?}, got {shape:?}",
                step_state.shape
            )));
        }
    }
    run(StepOutcomeWriter {
        rewards: send_slice_from_buffer(py, &rewards_buffer, "rewards")?,
        terminated: send_slice_from_buffer(py, &terminated_buffer, "terminated")?,
        truncated: send_slice_from_buffer(py, &truncated_buffer, "truncated")?,
    })
}
