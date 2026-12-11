//! Android PackageInstaller bridge via OpenRigInstaller.

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jint;
use jni::JNIEnv;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Permission {
    Granted,
    NotGranted,
    NotDeclared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signer {
    Same,
    Different,
    Unknown,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct ApkInfo {
    pub same_package: bool,
    pub package: String,
    pub version_code: i64,
    pub signer: Signer,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstallEvent {
    pub status: i32,
    pub message: Option<String>,
}

static EVENTS: Mutex<VecDeque<InstallEvent>> = Mutex::new(VecDeque::new());
static RESUMED: AtomicBool = AtomicBool::new(false);

fn installer_class(j: &super::jvm::Jvm) -> Result<&GlobalRef, jni::errors::Error> {
    j.installer.as_ref().ok_or(jni::errors::Error::JavaException)
}

fn context() -> Result<GlobalRef, String> {
    let j = super::jvm::get()?;
    if j.installer.is_none() {
        return Err("this APK lacks OpenRigInstaller".into());
    }
    Ok(j.app_context.clone())
}

pub(crate) fn permission() -> Result<Permission, String> {
    let ctx = context()?;
    let code = super::jvm::with_env(|env, j| {
        env.call_static_method(
            super::jvm::class(installer_class(j)?),
            "canInstall",
            "(Landroid/content/Context;)I",
            &[JValue::Object(ctx.as_obj())],
        )?
        .i()
    })?;
    Ok(match code {
        1 => Permission::Granted,
        2 => Permission::NotDeclared,
        _ => Permission::NotGranted,
    })
}

pub(crate) fn open_settings() {
    let r = super::jvm::context().and_then(|ctx| {
        super::jvm::with_env(|env, j| {
            env.call_static_method(
                super::jvm::class(installer_class(j)?),
                "openSettings",
                "(Landroid/content/Context;)V",
                &[JValue::Object(ctx.as_obj())],
            )?;
            Ok(())
        })
    });
    if let Err(e) = r {
        log::warn!("install settings: {e}");
    }
}

pub(crate) fn installed() -> Result<(i64, String), String> {
    let ctx = context()?;
    super::jvm::with_env(|env, j| {
        let code = env
            .call_static_method(
                super::jvm::class(installer_class(j)?),
                "installedVersionCode",
                "(Landroid/content/Context;)J",
                &[JValue::Object(ctx.as_obj())],
            )?
            .j()?;
        let pkg = env
            .call_static_method(
                super::jvm::class(installer_class(j)?),
                "packageName",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(ctx.as_obj())],
            )?
            .l()?;
        let pkg = opt_string(env, pkg)?.unwrap_or_default();
        Ok((code, pkg))
    })
}

fn opt_string(env: &mut JNIEnv, o: JObject) -> Result<Option<String>, jni::errors::Error> {
    if o.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(o))?.into()))
}

pub(crate) fn inspect(path: &Path) -> Result<ApkInfo, String> {
    let ctx = context()?;
    super::jvm::with_env(|env, j| {
        let p = env.new_string(path.to_string_lossy())?;
        let info = env
            .call_static_method(
                super::jvm::class(installer_class(j)?),
                "inspect",
                "(Landroid/content/Context;Ljava/lang/String;)Lcom/askit/btmidicontroller/platform/OpenRigInstaller$ApkInfo;",
                &[JValue::Object(ctx.as_obj()), JValue::Object(&p)],
            )?
            .l()?;
        let error = env.get_field(&info, "error", "Ljava/lang/String;")?.l()?;
        if let Some(e) = opt_string(env, error)? {
            return Ok(Err(e));
        }
        let package = env.get_field(&info, "packageName", "Ljava/lang/String;")?.l()?;
        let package = opt_string(env, package)?.unwrap_or_default();
        let same_package = env.get_field(&info, "samePackage", "Z")?.z()?;
        let version_code = env.get_field(&info, "versionCode", "J")?.j()?;
        let signer = match env.get_field(&info, "signer", "I")?.i()? {
            1 => Signer::Same,
            2 => Signer::Different,
            _ => Signer::Unknown,
        };
        let sha = env.get_field(&info, "sha256", "Ljava/lang/String;")?.l()?;
        let sha256 = opt_string(env, sha)?.unwrap_or_default();
        Ok(Ok(ApkInfo { same_package, package, version_code, signer, sha256 }))
    })?
}

pub(crate) fn install(path: &Path) -> Result<(), String> {
    let ctx = context()?;
    let error = super::jvm::with_env(|env, j| {
        let p = env.new_string(path.to_string_lossy())?;
        let e = env
            .call_static_method(
                super::jvm::class(installer_class(j)?),
                "install",
                "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(ctx.as_obj()), JValue::Object(&p)],
            )?
            .l()?;
        opt_string(env, e)
    })?;
    match error {
        None => Ok(()),
        Some(e) => Err(e),
    }
}

pub(crate) fn take_event() -> Option<InstallEvent> {
    EVENTS.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
}

pub(crate) fn take_resumed() -> bool {
    RESUMED.swap(false, Ordering::AcqRel)
}

pub(crate) extern "system" fn native_install_status<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    status: jint,
    message: JString<'l>,
) {
    let message = if message.is_null() { None } else { env.get_string(&message).ok().map(String::from) };
    let _ = std::panic::catch_unwind(move || {
        log::info!("installer: status {status} {}", message.as_deref().unwrap_or(""));
        EVENTS.lock().unwrap_or_else(|e| e.into_inner()).push_back(InstallEvent { status, message });
        crate::platform::wake::wake();
    });
}

pub(crate) extern "system" fn native_resumed<'l>(_env: JNIEnv<'l>, _class: JClass<'l>) {
    let _ = std::panic::catch_unwind(|| {
        RESUMED.store(true, Ordering::Release);
        crate::platform::wake::wake();
    });
}
