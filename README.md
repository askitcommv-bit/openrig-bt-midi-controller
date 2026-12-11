# OpenRig BT Midi

**Your phone or tablet as a standalone Bluetooth LE MIDI controller you design**, by **[askit.fun](https://askit.fun)**.

Built in the OpenRig dark visual design language so it feels right at home alongside OpenRig, while staying 100% standalone and compatible with any standard Bluetooth LE MIDI 1.0 host: OpenRig, macOS, iPhone/iPad, Windows, Linux, DAWs, synth apps, and hardware BLE MIDI adapters.

<p align="center"><img src="android/icon-512.png" width="160" alt="OpenRig BT Midi icon"></p>

**[Support OpenRig](https://askit.fun/openrig/support/?app=btmidi)**: Free, open source, no ads and no tracking.

## Download

Android 8.0 or later, on a phone or tablet with Bluetooth LE peripheral support (almost every device since 2017).

1. Open the **[latest release](https://github.com/askitcommv-bit/openrig-bt-midi/releases/latest)** on your phone and download `OpenRig-BT-Midi-vX.Y.Z-android.N.apk`.
2. Open it to install (Android asks once to allow installs from your browser or file manager).
3. Open **OpenRig BT Midi** and allow **Nearby devices** (Android's Bluetooth permission; never used for location).

Each APK ships with a `.sha256` sidecar. The app checks GitHub for updates on startup (and once a day in use), verifies SHA-256 checksums, and installs updates via Android's `PackageInstaller`. Use Settings > **Updates...** to check manually.

## Connect to any BLE MIDI host

The app advertises the standard BLE-MIDI 1.0 service (`03B80E5A-EDE8-4B33-A751-6CE34EC4C700`) under your phone's Bluetooth name ("Waiting for a host"):

| Host | How to connect |
|---|---|
| **OpenRig** (Android, Windows, macOS) | Bluetooth MIDI controllers: **Scan**, then **Use** next to the phone. No pairing needed. |
| **macOS** | Audio MIDI Setup > Window > Show MIDI Studio > Bluetooth icon: **Connect**. |
| **iPhone / iPad** | Your music app's Bluetooth MIDI menu (e.g. GarageBand: Settings > Advanced > Bluetooth MIDI Devices). |
| **Windows** | Settings > Bluetooth & devices > Add device > Bluetooth (native on Windows MIDI Services, or with a bridge like MIDIberry). |
| **Linux** | `bluetoothctl`: scan, pair, connect; BlueZ's MIDI plugin exposes an ALSA MIDI port. |
| **Hardware BLE MIDI adapters** | Pair/connect from any BLE MIDI central device (e.g. WIDI Master/Jack/Uhost). |

Multiple hosts can connect simultaneously. A foreground service notification keeps the Bluetooth link alive while the app is in the background, with a **Stop** button to end it.

## Features

- **Controls:** pads (momentary or toggle; CC on/off values, notes with velocity, program change with optional bank select, page switching), faders and knobs (CC with custom ranges, 14-bit CC, pitch bend, channel pressure, optional spring-back), XY pads (two continuous axes at once), text labels/dividers, and **tilt** (pitch/roll sensor mapped to CC or pitch bend).
- **Bidirectional host feedback:** when the host sends back a matching CC, note, or program change, the pad lights to reflect the host's live state.
- **Custom layouts & templates:** unlimited multi-page landscape or portrait layouts. Starts with **Footswitch** (4 big switches on CC 20-23, matching OpenRig's out-of-the-box mapping), plus Footswitch + Expression, 16-Preset Grid, Mixer, Knob Bank, Two-Page Performance, and Blank templates.
- **Built-in editor:** hold the pencil button for 1 second to unlock editing, then add, drag, resize, copy, delete, snap to grid, undo/redo, and customize labels, colors, and MIDI messages.
- **Import, export & share:** layouts use `.btmidi.json`; export to files, share via Android's share sheet, or open a `.btmidi.json` file directly into the app.
- **Low latency:** immediate notify when idle, packet coalescing for continuous faders/knobs, and optional 7.5 ms low-latency connection interval request.

## Build from source

This repository is completely standalone (Rust + `egui`/`eframe` + small JDK 11 Android helpers, no Gradle):

```powershell
# Run unit tests
cargo test

# Desktop UI preview (no Bluetooth)
cargo run --bin bt-midi-preview -- --portrait

# Build signed Android APK (and install via adb)
powershell -ExecutionPolicy Bypass -File packaging\build-apk.ps1 -Install
```

See [packaging/README.md](packaging/README.md) for SDK/NDK/signing setup, and [TESTING.md](TESTING.md) plus `tools/ble-midi-probe/probe.py` for real-device Bluetooth latency testing.

## License

Dual-licensed under MIT or Apache-2.0. Made by [askit.fun](https://askit.fun).
