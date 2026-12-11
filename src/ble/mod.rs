//! Standalone Bluetooth LE MIDI 1.0 codec and Android BLE MIDI peripheral driver.

pub mod packet;

#[cfg(target_os = "android")]
pub mod peripheral;

#[cfg(target_os = "android")]
pub(crate) use android_support::{jerr, ACTIVITY};

#[cfg(target_os = "android")]
mod android_support {
    use jni::objects::{GlobalRef, JObject};
    use jni::{JNIEnv, JavaVM};
    use std::sync::OnceLock;

    pub(crate) static ACTIVITY: OnceLock<GlobalRef> = OnceLock::new();

    pub(crate) fn jerr(env: &mut JNIEnv, e: jni::errors::Error) -> String {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        e.to_string()
    }

    /// Registers the running Android Activity for Bluetooth permission and enable prompts.
    ///
    /// # Safety
    /// `activity` must be a valid JNI reference to the running Activity.
    pub unsafe fn set_activity(activity: *mut std::ffi::c_void) -> Result<(), String> {
        let ctx = ndk_context::android_context();
        let vm = JavaVM::from_raw(ctx.vm().cast()).map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
        let obj = JObject::from_raw(activity.cast());
        let g = env.new_global_ref(obj).map_err(|e| jerr(&mut env, e))?;
        let _ = ACTIVITY.set(g);
        Ok(())
    }
}
