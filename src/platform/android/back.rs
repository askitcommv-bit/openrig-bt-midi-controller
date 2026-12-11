//! Android Back button / gesture handler.

use jni::objects::{JClass, JValue};
use jni::JNIEnv;
use std::sync::atomic::{AtomicBool, Ordering};

static PENDING: AtomicBool = AtomicBool::new(false);

pub(crate) extern "system" fn native_back<'l>(_env: JNIEnv<'l>, _class: JClass<'l>) {
    let _ = std::panic::catch_unwind(|| {
        PENDING.store(true, Ordering::Release);
        crate::platform::wake::wake();
    });
}

pub(crate) fn take() -> bool {
    PENDING.swap(false, Ordering::AcqRel)
}

pub(crate) fn to_background() {
    let Some((activity, _)) = super::jvm::activity() else { return };
    if let Err(e) = super::jvm::with_env(|env, j| {
        env.call_static_method(
            super::jvm::class(&j.activity_class),
            "toBackground",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(activity.as_obj())],
        )?;
        Ok(())
    }) {
        log::warn!("Back: can't move to the background: {e}");
    }
}
