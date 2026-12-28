//! The front camera on Android, tracked: a [`Frame`] for every picture.
//!
//! The Java helper `fun.askit.openrig.face.OpenRigFaceCamera` hands over the newest picture on a
//! camera thread; the tracker and the app's `on_event` run right there, so a value can go out as
//! MIDI without waiting for the UI. [`start`] and [`stop`] return at once.
//!
//! The app's APK needs: this crate's `android/java`, `android/libs.psd1` (LiteRT and the models),
//! and the `CAMERA` permission, granted before [`start`].

use crate::{litert::LiteRt, Level, Points, Tracker, Yuv};
use jni::objects::{GlobalRef, JByteArray, JByteBuffer, JClass, JObject, JString, JValue};
use jni::sys::{jfloat, jint, jlong, jstring};
use jni::{JNIEnv, JavaVM, NativeMethod};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const JAVA_CLASS: &str = "fun.askit.openrig.face.OpenRigFaceCamera";
const LIBRARY: &str = "libLiteRt.so";
/// One fast core stays free for everything else; more threads were no quicker.
const THREADS: usize = 3;

/// Keeps this thread, and the model threads it starts, on the fastest cores: one slow core among
/// them holds all the others up. Gives how many threads to use.
fn use_fast_cores() -> i32 {
    extern "C" {
        fn sched_setaffinity(pid: i32, size: usize, mask: *const u64) -> i32;
    }
    let speed = |i: usize| -> Option<u32> {
        std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/cpuinfo_max_freq")).ok()?.trim().parse().ok()
    };
    let mut cores: Vec<(u32, usize)> = (0..64).map_while(|i| Some((speed(i)?, i))).collect();
    cores.sort_unstable_by(|a, b| b.cmp(a));
    // Whole groups of equal cores, until there's one more than there are threads.
    let Some(slowest) = cores.get(THREADS).or(cores.last()).map(|c| c.0) else { return 2 };
    let fast: Vec<usize> = cores.iter().filter(|c| c.0 >= slowest).map(|c| c.1).collect();
    let mask = fast.iter().fold(0u64, |m, i| m | 1 << i);
    // SAFETY: Linux's call for the current thread (0), with a mask of the size given.
    if unsafe { sched_setaffinity(0, size_of::<u64>(), &mask) } != 0 {
        log::warn!("face: the fast cores aren't ours to pick");
    }
    THREADS.min(fast.len()) as i32
}

/// What one picture gave.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// `None`: no face in it.
    pub points: Option<Points>,
    /// How far the phone leaned when it was taken ([`Level::lean_at`]): `points.turned(-lean)` is
    /// the face as seen by a level phone. `None` without a gravity sensor.
    pub lean: Option<f32>,
    /// From the sensor starting on the picture to the app having it.
    pub camera: Duration,
    /// Finding the face points in it.
    pub tracking: Duration,
    /// When the sensor started on the picture.
    pub taken: Instant,
}

#[derive(Debug, Clone)]
pub enum Event {
    Frame(Frame),
    /// The camera is off, and why.
    Failed(String),
}

type OnEvent = Box<dyn FnMut(Event) + Send>;

struct Run {
    id: i64,
    on_event: OnEvent,
    tracker: Option<Tracker<LiteRt>>,
    level: Level,
}

/// The newest run's number; pictures of an older one are dropped.
static NEWEST: AtomicI64 = AtomicI64::new(0);
/// Handed to the camera thread by [`start`], so that never waits for a picture being tracked.
static STARTING: Mutex<Option<Run>> = Mutex::new(None);
/// Used by the camera thread only.
static RUNNING: Mutex<Option<Run>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens the front camera at up to `max_fps` pictures a second. `on_event` runs on the camera
/// thread, for every picture.
pub fn start(max_fps: i32, on_event: impl FnMut(Event) + Send + 'static) -> Result<(), String> {
    let id = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
    *lock(&STARTING) = Some(Run { id, on_event: Box::new(on_event), tracker: None, level: Level::default() });
    call("start", "(Landroid/content/Context;JI)V", |j| vec![JValue::Object(j.context.as_obj()), JValue::Long(id), JValue::Int(max_fps)])
}

/// Lets the camera go.
pub fn stop() {
    NEWEST.fetch_add(1, Ordering::SeqCst);
    if let Err(e) = call("stop", "()V", |_| Vec::new()) {
        log::warn!("face camera: {e}");
    }
}

struct Java {
    vm: JavaVM,
    class: GlobalRef,
    context: GlobalRef,
}

fn call<'a>(name: &str, sig: &str, args: impl FnOnce(&'a Java) -> Vec<JValue<'a, 'a>>) -> Result<(), String> {
    static JAVA: OnceLock<Result<Java, String>> = OnceLock::new();
    let j = JAVA.get_or_init(init).as_ref().map_err(Clone::clone)?;
    let mut env = j.vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    let r = env.call_static_method(<&JClass>::from(j.class.as_obj()), name, sig, &args(j));
    r.map(|_| ()).map_err(|e| message(&mut env, e))
}

fn message(env: &mut JNIEnv, e: jni::errors::Error) -> String {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    e.to_string()
}

fn init() -> Result<Java, String> {
    let ctx = ndk_context::android_context();
    // SAFETY: ndk-context holds the process's JavaVM and Context for the life of the process.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let r = (|| {
        // The app's own loader: a native thread's `FindClass` only sees system classes.
        let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string(JAVA_CLASS)?;
        let class = JClass::from(env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?.l()?);
        let native = |name: &str, sig: &str, f: *mut std::ffi::c_void| NativeMethod { name: name.into(), sig: sig.into(), fn_ptr: f };
        env.register_native_methods(
            &class,
            &[
                native("nativeOpen", "(J[B[B)Ljava/lang/String;", native_open as *mut _),
                native("nativeFrame", "(JLjava/nio/ByteBuffer;ILjava/nio/ByteBuffer;Ljava/nio/ByteBuffer;IIIIIJIJ)V", native_frame as *mut _),
                native("nativeGravity", "(JJFFF)V", native_gravity as *mut _),
                native("nativeFailed", "(JLjava/lang/String;)V", native_failed as *mut _),
                native("nativeClosed", "(J)V", native_closed as *mut _),
            ],
        )?;
        Ok::<_, jni::errors::Error>((env.new_global_ref(&class)?, env.new_global_ref(&context)?))
    })();
    let (class, context) = r.map_err(|e| format!("{JAVA_CLASS}: {}", message(&mut env, e)))?;
    Ok(Java { vm, class, context })
}

extern "system" fn native_open<'l>(env: JNIEnv<'l>, _: JClass<'l>, id: jlong, detector: JByteArray<'l>, points: JByteArray<'l>) -> jstring {
    let problem = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(mut run) = lock(&STARTING).take_if(|r| r.id == id) else {
            return "Stopped before it started".to_string();
        };
        let models = (env.convert_byte_array(detector).map_err(|e| e.to_string()))
            .and_then(|d| Ok((d, env.convert_byte_array(points).map_err(|e| e.to_string())?)))
            .and_then(|(d, p)| LiteRt::load(LIBRARY, &d, &p, use_fast_cores()));
        let problem = match models {
            Ok(m) => {
                run.tracker = Some(Tracker::new(m));
                String::new()
            }
            Err(e) => e,
        };
        *lock(&RUNNING) = Some(run);
        problem
    }))
    .unwrap_or_else(|_| "The face models crashed".into());
    env.new_string(problem).map_or(std::ptr::null_mut(), JString::into_raw)
}

#[allow(clippy::too_many_arguments)]
extern "system" fn native_frame<'l>(
    env: JNIEnv<'l>,
    _: JClass<'l>,
    id: jlong,
    y: JByteBuffer<'l>,
    y_stride: jint,
    u: JByteBuffer<'l>,
    v: JByteBuffer<'l>,
    uv_stride: jint,
    uv_step: jint,
    width: jint,
    height: jint,
    turn: jint,
    age: jlong,
    display_turn: jint,
    middle: jlong,
) {
    let arrived = Instant::now();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if NEWEST.load(Ordering::SeqCst) != id {
            return;
        }
        let bytes = |b: &JByteBuffer| -> Option<&[u8]> {
            let (at, len) = (env.get_direct_buffer_address(b).ok()?, env.get_direct_buffer_capacity(b).ok()?);
            // SAFETY: the camera's buffer, which Java keeps open until this call returns.
            (!at.is_null()).then(|| unsafe { std::slice::from_raw_parts(at, len) })
        };
        let (Some(y), Some(u), Some(v)) = (bytes(&y), bytes(&u), bytes(&v)) else { return };
        let picture = Yuv { width: width as usize, height: height as usize, y, y_stride: y_stride as usize, u, v, uv_stride: uv_stride as usize, uv_step: uv_step as usize };
        let mut running = lock(&RUNNING);
        let Some(run) = running.as_mut().filter(|r| r.id == id) else { return };
        let Some(tracker) = run.tracker.as_mut() else { return };
        let lean = run.level.lean_at(middle, display_turn as u8);
        tracker.lean = lean.unwrap_or(0.0);
        // The mesh is in pixels already.
        let points = tracker.next(&picture, turn as u8).and_then(|f| Points::from_mesh(&f.mesh, 1.0, 1.0));
        let camera = Duration::from_nanos(age.max(0) as u64);
        let taken = arrived.checked_sub(camera).unwrap_or(arrived);
        (run.on_event)(Event::Frame(Frame { points, lean, camera, tracking: arrived.elapsed(), taken }));
    }));
}

extern "system" fn native_gravity<'l>(_: JNIEnv<'l>, _: JClass<'l>, id: jlong, at: jlong, x: jfloat, y: jfloat, z: jfloat) {
    if let Some(run) = lock(&RUNNING).as_mut().filter(|r| r.id == id) {
        run.level.push(at, [x, y, z]);
    }
}

extern "system" fn native_failed<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, id: jlong, why: JString<'l>) {
    let why: String = env.get_string(&why).map(Into::into).unwrap_or_default();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // Not opened yet (no permission, say): the run is still waiting in STARTING.
        let waiting = lock(&STARTING).take_if(|r| r.id == id);
        let mut running = lock(&RUNNING);
        if let Some(run) = waiting {
            *running = Some(run);
        }
        if let Some(run) = running.as_mut().filter(|r| r.id == id) {
            (run.on_event)(Event::Failed(why));
        }
    }));
}

extern "system" fn native_closed<'l>(_: JNIEnv<'l>, _: JClass<'l>, id: jlong) {
    let done = lock(&RUNNING).take_if(|r| r.id == id);
    drop(done);
}
