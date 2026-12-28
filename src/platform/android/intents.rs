//! Small OS services: the battery, runtime permissions, and opening URLs in Android's browser.

use jni::objects::JValue;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::platform::Battery;

const BATTERY_POLL: Duration = Duration::from_secs(10);
static BATTERY_CACHE: Mutex<(Option<Instant>, Option<Battery>)> = Mutex::new((None, None));

pub fn battery() -> Option<Battery> {
    let mut cache = BATTERY_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.0.is_some_and(|t| t.elapsed() < BATTERY_POLL) {
        return cache.1;
    }
    let packed = super::jvm::context()
        .and_then(|ctx| {
            super::jvm::with_env(|env, j| {
                env.call_static_method(
                    super::jvm::class(&j.platform),
                    "batteryInfo",
                    "(Landroid/content/Context;)I",
                    &[JValue::Object(ctx.as_obj())],
                )?
                .i()
            })
        })
        .unwrap_or(-1);
    let reading = Battery::from_packed(packed);
    cache.0 = Some(Instant::now());
    cache.1 = reading;
    reading
}

pub fn open_url(url: &str) {
    let r = super::jvm::context().and_then(|ctx| {
        super::jvm::with_env(|env, j| {
            let u = env.new_string(url)?;
            env.call_static_method(
                super::jvm::class(&j.platform),
                "openUrl",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(ctx.as_obj()), JValue::Object(&u)],
            )?;
            Ok(())
        })
    });
    if let Err(e) = r {
        log::warn!("open_url {}: {e}", crate::platform::url_for_log(url));
    }
}

/// Whether the user granted `permission`.
pub fn permission_granted(permission: &str) -> bool {
    let granted = super::jvm::with_env(|env, j| {
        let p = env.new_string(permission)?;
        env.call_method(j.app_context.as_obj(), "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&p)])?.i()
    });
    granted == Ok(0)
}

/// Shows Android's dialog for `permission` on the Activity's UI thread.
pub fn request_permission(permission: &str) -> Result<(), String> {
    let (act, _) = super::jvm::activity().ok_or("no activity to ask from")?;
    let shown = super::jvm::with_env(|env, j| {
        let p = env.new_string(permission)?;
        let arr = env.new_object_array(1, "java/lang/String", &p)?;
        env.call_static_method(
            super::jvm::class(&j.platform),
            "requestPermissions",
            "(Landroid/content/Context;[Ljava/lang/String;I)Z",
            &[JValue::Object(act.as_obj()), JValue::Object(&arr), JValue::Int(4711)],
        )?
        .z()
    })?;
    shown.then_some(()).ok_or_else(|| "not an activity".into())
}

/// Opens Android's page with this app's permissions.
pub fn open_app_settings() -> Result<(), String> {
    let ctx = super::jvm::context()?;
    super::jvm::with_env(|env, j| {
        env.call_static_method(super::jvm::class(&j.platform), "openAppSettings", "(Landroid/content/Context;)V", &[JValue::Object(ctx.as_obj())])?;
        Ok(())
    })
}
