# What packaging/build-apk.ps1 builds for OpenRig BT MIDI Controller. Paths are relative to repo root.
@{
    Name           = "OpenRig BT MIDI Controller"
    # dist/<DistName>-v<version>.apk (the in-app updater looks for this on GitHub).
    DistName       = "OpenRig-BT-MIDI-Controller"
    Package        = "com.askit.btmidicontroller"
    Crate          = "openrig-bt-midi"
    LibName        = "openrig_bt_midi"
    # Android 8.0: BLE advertising with scan replies and GATT server notifications behave.
    MinSdk         = 26
    TargetSdk      = 35
    Abis           = @("arm64-v8a")
    Java           = @("android/java", "crates/openrig-face/android/java")
    # Face control: LiteRT and the face models.
    Libraries      = @("crates/openrig-face/android/libs.psd1")
    Res            = "android/res"
    Manifest       = "android/AndroidManifest.xml"
    LaunchActivity = "com.askit.btmidicontroller.platform.OpenRigActivity"
}
