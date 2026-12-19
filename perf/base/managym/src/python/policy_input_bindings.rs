//! Prepare retained policy input decisions in Rust while Python releases the GIL.
#![allow(clippy::useless_conversion)]

use std::{
    collections::HashMap,
    ffi::{c_int, c_void},
    sync::Arc,
};

use pyo3::{exceptions::PyValueError, ffi, prelude::*};

use crate::{FloatSlab, Slabs};
use crate::{PackedInputsHandle, Preparer, ProgramCatalog, ProgramEncoder};

// Prepared arrays may be writable NumPy views. The owner only exposes its
// allocation and never reads, resizes or lends out references to its elements.
enum Slab {
    AlignedFloats(FloatSlab),
    Indexes(Vec<i64>),
    Masks(Vec<u8>),
}

#[pyclass(name = "_PreparedBuffer", module = "managym._managym")]
struct PreparedBuffer(Slab);

#[pymethods]
impl PreparedBuffer {
    unsafe fn __getbuffer__(
        mut slf: PyRefMut<'_, Self>,
        view: *mut ffi::Py_buffer,
        flags: c_int,
    ) -> PyResult<()> {
        fn region<T>(values: &mut Vec<T>) -> (*mut c_void, isize) {
            (
                values.as_mut_ptr().cast(),
                (values.len() * size_of::<T>()) as isize,
            )
        }
        let (pointer, length) = match &mut slf.0 {
            Slab::AlignedFloats(values) => {
                let (pointer, elements) = values.raw_parts();
                (pointer.cast(), (elements * size_of::<f32>()) as isize)
            }
            Slab::Indexes(values) => region(values),
            Slab::Masks(values) => region(values),
        };
        // The buffer holds a reference to this owner, keeping the pointer live
        // until all consumers release it. The initialized bytes permit writes.
        if ffi::PyBuffer_FillInfo(view, slf.as_ptr(), pointer, length, 0, flags) < 0 {
            Err(PyErr::fetch(slf.py()))
        } else {
            Ok(())
        }
    }
}

type SlabBuffers = [Py<PreparedBuffer>; 3];
type ArrayDescriptions = Vec<(String, usize, usize, Vec<usize>)>;

fn slab_buffers(py: Python<'_>, slabs: Slabs) -> PyResult<(SlabBuffers, ArrayDescriptions)> {
    let Slabs {
        arrays,
        floats,
        indexes,
        masks,
    } = slabs;
    let buffers = [
        Py::new(py, PreparedBuffer(Slab::AlignedFloats(floats)))?,
        Py::new(py, PreparedBuffer(Slab::Indexes(indexes)))?,
        Py::new(py, PreparedBuffer(Slab::Masks(masks)))?,
    ];
    let descriptions = arrays
        .into_iter()
        .map(|a| (a.name, a.dtype, a.start, a.shape))
        .collect();
    Ok((buffers, descriptions))
}

type Word = (u16, i32);
type CardRules = Vec<Vec<Vec<Word>>>;

fn program_encoder(name: &str) -> PyResult<ProgramEncoder> {
    match name {
        "gru" => Ok(ProgramEncoder::Gru),
        "separate-gru" => Ok(ProgramEncoder::SeparateGru),
        "transformer" => Ok(ProgramEncoder::Transformer),
        _ => Err(PyValueError::new_err(format!(
            "unknown policy input encoder {name}"
        ))),
    }
}

#[pyclass(name = "_ProgramCatalog", frozen, module = "managym._managym")]
struct Catalog(Arc<ProgramCatalog>);

#[pymethods]
impl Catalog {
    #[new]
    fn new(
        py: Python<'_>,
        words: HashMap<Word, i64>,
        card_rules: CardRules,
        log_counts: Vec<f32>,
    ) -> PyResult<Self> {
        py.allow_threads(|| ProgramCatalog::new(words, card_rules, log_counts))
            .map(|catalog| Self(Arc::new(catalog)))
            .map_err(PyValueError::new_err)
    }

    fn card_bank(&self, py: Python<'_>) -> CardRules {
        py.allow_threads(|| self.0.card_bank())
    }

    fn prepare_card_batch(
        &self,
        py: Python<'_>,
        definitions: Vec<i32>,
        encoder: &str,
    ) -> PyResult<(SlabBuffers, ArrayDescriptions, Vec<usize>)> {
        let encoder = program_encoder(encoder)?;
        let (slabs, steps) = py
            .allow_threads(|| self.0.prepare_card_batch(&definitions, encoder))
            .map_err(PyValueError::new_err)?;
        let (buffers, descriptions) = slab_buffers(py, slabs)?;
        Ok((buffers, descriptions, steps))
    }
}

#[pyclass(name = "_Preparer", frozen, module = "managym._managym")]
struct PyPreparer(Preparer);

type Prepared = (
    SlabBuffers,
    ArrayDescriptions,
    Vec<usize>,
    Vec<usize>,
    Vec<i32>,
    Option<Vec<usize>>,
);

#[pymethods]
impl PyPreparer {
    #[new]
    fn new(
        catalog: &Catalog,
        columns: Vec<(Word, Vec<String>)>,
        viewer_column: (Word, usize),
        card_frames: bool,
    ) -> PyResult<Self> {
        Preparer::new(Arc::clone(&catalog.0), columns, viewer_column, card_frames)
            .map(Self)
            .map_err(PyValueError::new_err)
    }

    fn prepare_rows(
        &self,
        py: Python<'_>,
        owners: Vec<Py<PackedInputsHandle>>,
        selection: Vec<(usize, usize)>,
        action_capacity: usize,
        encoder: &str,
        prepare_cards: bool,
    ) -> PyResult<Prepared> {
        let encoder = program_encoder(encoder)?;
        let owners: Vec<_> = owners
            .iter()
            .map(|owner| Arc::clone(&owner.borrow(py).0))
            .collect();
        let out = py
            .allow_threads(|| {
                let owners: Vec<_> = owners.iter().map(Arc::as_ref).collect();
                self.0
                    .prepare_rows(&owners, &selection, action_capacity, encoder, prepare_cards)
            })
            .map_err(PyValueError::new_err)?;
        let (buffers, descriptions) = slab_buffers(py, out.slabs)?;
        Ok((
            buffers,
            descriptions,
            out.node_lengths,
            out.program_steps,
            out.card_definitions,
            out.card_steps,
        ))
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.setattr("_PreparedBuffer", py.get_type_bound::<PreparedBuffer>())?;
    module.setattr("_PackedInputs", py.get_type_bound::<PackedInputsHandle>())?;
    module.setattr("_ProgramCatalog", py.get_type_bound::<Catalog>())?;
    module.setattr("_Preparer", py.get_type_bound::<PyPreparer>())
}
