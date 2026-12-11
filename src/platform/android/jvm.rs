//! JVM bridge for OpenRig BT Midi's Android Java helpers (`com.askit.btmidicontroller.platform.*`).

use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::{JNIEnv, JavaVM, NativeMethod};
use std::sync::{OnceLock, RwLock};

pub const ACTIVITY_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigActivity";
pub const DOCUMENTS_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigDocuments";
pub(crate) const PLATFORM_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigPlatform";
pub(crate) const FILES_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigFiles";
pub(crate) const HTTP_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigHttp";
pub(crate) const INSTALLER_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigInstaller";
pub(crate) const WINDOW_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigWindow";
pub(crate) const PROMPT_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigPrompt";
pub(crate) const SHARE_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigShare";
pub(crate) const MOTION_CLASS: &str = "com.askit.btmidicontroller.platform.OpenRigMotion";

pub(crate) struct Jvm {
    pub vm: JavaVM,
    pub app_context: GlobalRef,
    pub activity_class: GlobalRef,
    pub documents: GlobalRef,
    pub platform: GlobalRef,
    pub files: GlobalRef,
    pub http: GlobalRef,
    pub installer: Option<GlobalRef>,
    pub window: Option<GlobalRef>,
    pub prompt: Option<GlobalRef>,
    pub share: Option<GlobalRef>,
    pub motion: Option<GlobalRef>,
}

static JVM: OnceLock<Result<Jvm, String>> = OnceLock::new();
static ACTIVITY: RwLock<Option<(GlobalRef, bool)>> = RwLock::new(None);

pub(crate) fn get() -> Result<&'static Jvm, String> {
    JVM.get_or_init(init).as_ref().map_err(Clone::clone)
}

pub(crate) fn jerr(env: &mut JNIEnv, e: jni::errors::Error) -> String {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    e.to_string()
}

pub(crate) fn with_env<T>(f: impl FnOnce(&mut JNIEnv, &Jvm) -> Result<T, jni::errors::Error>) -> Result<T, String> {
    let j = get()?;
    let mut env = j.vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    env.with_local_frame(32, |env| f(env, j)).map_err(|e| jerr(&mut env, e))
}

pub(crate) fn class(r: &GlobalRef) -> &JClass<'static> {
    <&JClass>::from(r.as_obj())
}

pub(crate) fn activity() -> Option<(GlobalRef, bool)> {
    ACTIVITY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn context() -> Result<GlobalRef, String> {
    match activity() {
        Some((a, _)) => Ok(a),
        None => Ok(get()?.app_context.clone()),
    }
}

/// # Safety
/// `activity` must be a valid JNI reference to the running Activity.
pub(crate) unsafe fn set_activity(activity: *mut std::ffi::c_void) -> Result<bool, String> {
    let obj = JObject::from_raw(activity.cast());
    let (global, is_ours) = with_env(|env, j| {
        let is_ours = env.is_instance_of(&obj, class(&j.activity_class))?;
        Ok((env.new_global_ref(&obj)?, is_ours))
    })?;
    *ACTIVITY.write().unwrap_or_else(|e| e.into_inner()) = Some((global, is_ours));
    Ok(is_ours)
}

fn init() -> Result<Jvm, String> {
    let ctx = ndk_context::android_context();
    // SAFETY: ndk-context holds the process's JavaVM and Application for the life of the process.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    load_classes(&mut env, ctx.context(), &vm)
}

fn load_classes(env: &mut JNIEnv, app_context: *mut std::ffi::c_void, vm: &JavaVM) -> Result<Jvm, String> {
    // SAFETY: ndk-context's Application reference.
    let app = unsafe { JObject::from_raw(app_context.cast()) };
    let r = (|| {
        let loader = env.call_method(&app, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let mut load = |name: &str| -> Result<GlobalRef, jni::errors::Error> {
            let jname = env.new_string(name)?;
            let class = env
                .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&jname)])?
                .l()?;
            env.new_global_ref(class)
        };
        let activity_class = load(ACTIVITY_CLASS)?;
        let documents = load(DOCUMENTS_CLASS)?;
        let platform = load(PLATFORM_CLASS)?;
        let files = load(FILES_CLASS)?;
        let http = load(HTTP_CLASS)?;
        let installer = load(INSTALLER_CLASS);
        let window = load(WINDOW_CLASS);
        let prompt = load(PROMPT_CLASS);
        let share = load(SHARE_CLASS);
        let motion = load(MOTION_CLASS);
        let mut optional = |name: &str, r: Result<GlobalRef, jni::errors::Error>, off: &str| match r {
            Ok(c) => Some(c),
            Err(e) => {
                let e = jerr(env, e);
                log::warn!("{name} missing, so {off} are off: {e}");
                None
            }
        };
        let installer = optional(INSTALLER_CLASS, installer, "in-app updates");
        let window = optional(WINDOW_CLASS, window, "insets, orientation, immersive mode and haptics");
        let prompt = optional(PROMPT_CLASS, prompt, "native text prompts");
        let share = optional(SHARE_CLASS, share, "sharing and opened files");
        let motion = optional(MOTION_CLASS, motion, "tilt readings");

        let native = |name: &str, sig: &str, f: *mut std::ffi::c_void| NativeMethod { name: name.into(), sig: sig.into(), fn_ptr: f };
        env.register_native_methods(
            class(&activity_class),
            &[
                native("nativeBack", "()V", super::back::native_back as *mut _),
                native("nativeFileResult", "(JI[Ljava/lang/String;Ljava/lang/String;)V", super::files::native_file_result as *mut _),
            ],
        )?;
        env.register_native_methods(
            class(&http),
            &[native("nativeProgress", "(JJJ)Z", super::http::native_progress as *mut _)],
        )?;
        if let Some(c) = &installer {
            env.register_native_methods(
                class(c),
                &[
                    native("nativeInstallStatus", "(ILjava/lang/String;)V", super::installer::native_install_status as *mut _),
                    native("nativeResumed", "()V", super::installer::native_resumed as *mut _),
                ],
            )?;
        }
        if let Some(c) = &window {
            env.register_native_methods(class(c), &[native("nativeInsets", "(IIII)V", super::insets::native_insets as *mut _)])?;
        }
        if let Some(c) = &prompt {
            env.register_native_methods(class(c), &[native("nativePromptResult", "(JLjava/lang/String;)V", super::prompt::native_result as *mut _)])?;
        }
        if let Some(c) = &share {
            env.register_native_methods(class(c), &[native("nativeOpened", "(Ljava/lang/String;Ljava/lang/String;)V", super::files::native_opened as *mut _)])?;
        }
        if let Some(c) = &motion {
            env.register_native_methods(class(c), &[native("nativeTilt", "(FFJ)V", super::motion::native_tilt as *mut _)])?;
        }
        env.call_static_method(class(&activity_class), "nativesReady", "(Z)V", &[JValue::Bool(1)])?;
        if let Some(c) = &installer {
            env.call_static_method(class(c), "nativesReady", "()V", &[])?;
        }
        if let Some(c) = &window {
            env.call_static_method(class(c), "nativesReady", "()V", &[])?;
        }
        // SAFETY: same JavaVM pointer ndk-context holds.
        let vm = unsafe { JavaVM::from_raw(vm.get_java_vm_pointer()) }?;
        Ok::<_, jni::errors::Error>(Jvm {
            vm,
            app_context: env.new_global_ref(&app)?,
            activity_class,
            documents,
            platform,
            files,
            http,
            installer,
            window,
            prompt,
            share,
            motion,
        })
    })();
    r.map_err(|e| format!("Android Java helpers ({ACTIVITY_CLASS}): {}", jerr(env, e)))
}
