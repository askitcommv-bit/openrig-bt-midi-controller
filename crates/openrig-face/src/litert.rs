//! Runs the face models with LiteRT (formerly TensorFlow Lite) through its C interface, loaded at
//! run time (on Android: the APK's `libLiteRt.so`).
//!
//! LiteRT alone, not MediaPipe's ready-made Face Landmarker: that library carries a usage-report
//! uploader, and nothing about the player's face may leave the phone.

use crate::track::Models;
use libloading::Library;
use std::ffi::{c_int, c_void};
use std::sync::Arc;

type Ptr = *mut c_void;

/// `TfLiteXNNPackDelegateOptions`: first its thread count, then fields that differ between LiteRT
/// versions and stay at their defaults. Larger than any version's, so there's always room.
#[repr(C)]
struct XnnOptions {
    threads: i32,
    rest: [u32; 63],
}

struct Api {
    model_create: unsafe extern "C" fn(*const c_void, usize) -> Ptr,
    model_delete: unsafe extern "C" fn(Ptr),
    options_create: unsafe extern "C" fn() -> Ptr,
    options_threads: unsafe extern "C" fn(Ptr, i32),
    options_delegate: unsafe extern "C" fn(Ptr, Ptr),
    options_delete: unsafe extern "C" fn(Ptr),
    xnn_options: unsafe extern "C" fn() -> XnnOptions,
    xnn_create: unsafe extern "C" fn(*const XnnOptions) -> Ptr,
    xnn_delete: unsafe extern "C" fn(Ptr),
    create: unsafe extern "C" fn(Ptr, Ptr) -> Ptr,
    delete: unsafe extern "C" fn(Ptr),
    allocate: unsafe extern "C" fn(Ptr) -> c_int,
    invoke: unsafe extern "C" fn(Ptr) -> c_int,
    input: unsafe extern "C" fn(Ptr, i32) -> Ptr,
    output: unsafe extern "C" fn(Ptr, i32) -> Ptr,
    copy_in: unsafe extern "C" fn(Ptr, *const c_void, usize) -> c_int,
    data: unsafe extern "C" fn(Ptr) -> Ptr,
    bytes: unsafe extern "C" fn(Ptr) -> usize,
    _library: Library,
}

impl Api {
    fn load(library: &str) -> Result<Self, libloading::Error> {
        // SAFETY: LiteRT's C API; the signatures above are those of its `c_api.h`.
        unsafe {
            let l = Library::new(library)?;
            Ok(Api {
                model_create: *l.get(b"TfLiteModelCreate\0")?,
                model_delete: *l.get(b"TfLiteModelDelete\0")?,
                options_create: *l.get(b"TfLiteInterpreterOptionsCreate\0")?,
                options_threads: *l.get(b"TfLiteInterpreterOptionsSetNumThreads\0")?,
                options_delegate: *l.get(b"TfLiteInterpreterOptionsAddDelegate\0")?,
                options_delete: *l.get(b"TfLiteInterpreterOptionsDelete\0")?,
                xnn_options: *l.get(b"TfLiteXNNPackDelegateOptionsDefault\0")?,
                xnn_create: *l.get(b"TfLiteXNNPackDelegateCreate\0")?,
                xnn_delete: *l.get(b"TfLiteXNNPackDelegateDelete\0")?,
                create: *l.get(b"TfLiteInterpreterCreate\0")?,
                delete: *l.get(b"TfLiteInterpreterDelete\0")?,
                allocate: *l.get(b"TfLiteInterpreterAllocateTensors\0")?,
                invoke: *l.get(b"TfLiteInterpreterInvoke\0")?,
                input: *l.get(b"TfLiteInterpreterGetInputTensor\0")?,
                output: *l.get(b"TfLiteInterpreterGetOutputTensor\0")?,
                copy_in: *l.get(b"TfLiteTensorCopyFromBuffer\0")?,
                data: *l.get(b"TfLiteTensorData\0")?,
                bytes: *l.get(b"TfLiteTensorByteSize\0")?,
                _library: l,
            })
        }
    }
}

struct Net {
    api: Arc<Api>,
    model: Ptr,
    interpreter: Ptr,
    /// XNNPACK, the fast CPU kernels: several times the speed, and off unless asked for.
    fast: Ptr,
    /// The model file, which LiteRT keeps reading from: 16-byte aligned, as it wants it.
    _file: Vec<u128>,
}

// SAFETY: an interpreter may move between threads; it's only used through `&mut`.
unsafe impl Send for Net {}

impl Net {
    fn new(api: &Arc<Api>, file: &[u8], threads: i32, what: &str) -> Result<Self, String> {
        let mut held = vec![0u128; file.len().div_ceil(16)];
        // SAFETY: `held` has room for `file`; every pointer is checked before use, and `Net`'s Drop
        // frees what was made.
        unsafe {
            std::ptr::copy_nonoverlapping(file.as_ptr(), held.as_mut_ptr().cast::<u8>(), file.len());
            let model = (api.model_create)(held.as_ptr().cast(), file.len());
            if model.is_null() {
                return Err(format!("The {what} model can't be read"));
            }
            let options = (api.options_create)();
            (api.options_threads)(options, threads);
            let fast = (api.xnn_create)(&XnnOptions { threads, ..(api.xnn_options)() });
            if !fast.is_null() {
                (api.options_delegate)(options, fast);
            }
            let interpreter = (api.create)(model, options);
            (api.options_delete)(options);
            let net = Net { api: Arc::clone(api), model, interpreter, fast, _file: held };
            if interpreter.is_null() || (api.allocate)(interpreter) != 0 {
                return Err(format!("The {what} model can't run on this device"));
            }
            Ok(net)
        }
    }

    fn run(&mut self, input: &[f32]) -> Option<()> {
        // SAFETY: the interpreter is live and its tensors allocated; LiteRT checks the size.
        unsafe {
            let t = (self.api.input)(self.interpreter, 0);
            let ok = !t.is_null() && (self.api.copy_in)(t, input.as_ptr().cast(), size_of_val(input)) == 0 && (self.api.invoke)(self.interpreter) == 0;
            ok.then_some(())
        }
    }

    fn output(&self, i: i32) -> Option<&[f32]> {
        // SAFETY: both models' outputs are float32; the data lives until the next `run`.
        unsafe {
            let t = (self.api.output)(self.interpreter, i);
            if t.is_null() {
                return None;
            }
            let data = (self.api.data)(t);
            (!data.is_null()).then(|| std::slice::from_raw_parts(data.cast::<f32>(), (self.api.bytes)(t) / 4))
        }
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        // SAFETY: made by the same API, used by nobody else.
        unsafe {
            if !self.interpreter.is_null() {
                (self.api.delete)(self.interpreter);
            }
            if !self.fast.is_null() {
                (self.api.xnn_delete)(self.fast);
            }
            (self.api.model_delete)(self.model);
        }
    }
}

/// MediaPipe's face detector and points model, on the processor.
pub struct LiteRt {
    detector: Net,
    points: Net,
}

impl LiteRt {
    /// `detector`: `face_detector.tflite`; `points`: `face_landmarks_detector.tflite` (both from
    /// MediaPipe's `face_landmarker.task`).
    pub fn load(library: &str, detector: &[u8], points: &[u8], threads: i32) -> Result<Self, String> {
        let api = Arc::new(Api::load(library).map_err(|e| format!("LiteRT didn't load: {e}"))?);
        Ok(Self { detector: Net::new(&api, detector, threads, "face detector")?, points: Net::new(&api, points, threads, "face points")? })
    }
}

impl Models for LiteRt {
    fn detect(&mut self, picture: &[f32]) -> Option<(&[f32], &[f32])> {
        self.detector.run(picture)?;
        Some((self.detector.output(0)?, self.detector.output(1)?))
    }

    fn points(&mut self, picture: &[f32]) -> Option<(&[f32], f32)> {
        self.points.run(picture)?;
        Some((self.points.output(0)?, *self.points.output(1)?.first()?))
    }
}
