# Android Packaging

`packaging/build-apk.ps1` builds a signed, 16 KB page-aligned Android APK without Gradle.

## Prerequisites
- Android SDK (`ANDROID_HOME` or `%LOCALAPPDATA%\Android\Sdk`) with `platforms;android-35` and `build-tools`
- Android NDK r26+ (`ANDROID_NDK_HOME` or under `$ANDROID_HOME/ndk/`)
- JDK 17+ (21 recommended) on `PATH`
- Rust with `rustup target add aarch64-linux-android`
- `cargo install cargo-ndk`

## Libraries
Face control needs LiteRT and two face models (both Apache-2.0). Fetch them once into `.build/android-libs`; each is checked against the SHA-256 in `crates/openrig-face/android/libs.psd1`:
```powershell
powershell -ExecutionPolicy Bypass -File packaging\fetch-libs.ps1
```

## Commands
Development build (debug keystore unless `packaging/keystore.properties` or `OPENRIG_ANDROID_KEYSTORE` is set):
```powershell
powershell -ExecutionPolicy Bypass -File packaging\build-apk.ps1 -Install
```

Signed release build (refuses debug key):
```powershell
powershell -ExecutionPolicy Bypass -File packaging\build-apk.ps1 -Release
```

Artifacts are written to `dist/OpenRig-BT-MIDI-Controller-v<version>.apk` with a matching `.sha256` sidecar and recorded in `dist/builds.tsv`. Existing versions are never overwritten (bump `Cargo.toml` for each new build).
