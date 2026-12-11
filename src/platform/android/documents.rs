//! Exposes the app's data folder in the Android Files app via OpenRigDocuments.

use jni::objects::JValue;
use std::path::Path;

pub(crate) fn configure(root: &Path, title: &str) {
    let r = super::jvm::with_env(|env, j| {
        let root = env.new_string(root.to_string_lossy())?;
        let title = env.new_string(title)?;
        env.call_static_method(
            super::jvm::class(&j.documents),
            "configure",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(j.app_context.as_obj()), JValue::Object(&root), JValue::Object(&title)],
        )?;
        Ok(())
    });
    if let Err(e) = r {
        log::warn!("documents provider: can't configure: {e}");
    }
}
