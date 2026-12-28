# Testing OpenRig BT Midi on real devices

The desktop preview (`cargo run --bin bt-midi-preview`) covers the UI. Bluetooth requires two real devices: a phone or tablet running OpenRig BT Midi, and any BLE MIDI host (OpenRig, macOS, iOS, Windows, Linux, or a hardware BLE MIDI central).

About 15 minutes. You need:
- the phone on USB `adb`;
- a BLE MIDI host (e.g. a tablet running OpenRig, a Mac, or a PC);
- a PC with Bluetooth and `pip install bleak` for round-trip latency measurements.

`$P` is the phone's adb serial (`adb devices`); the APK is the newest `dist/OpenRig-BT-Midi-v*.apk`.

## 1. Install and start (1 min)

```powershell
adb -s $P install -r dist/OpenRig-BT-Midi-v0.1.0-android.N.apk
adb -s $P shell am start -n com.askit.btmidicontroller/com.askit.btmidicontroller.platform.OpenRigActivity
```

Allow **Nearby devices** and notifications. Status reads **Waiting for a host**. Settings > Bluetooth shows the name hosts will list it under. Rename it if needed (up to 29 UTF-8 bytes so the full name fits in BLE scan responses).

## 2. Host connection (3 min)

Connect from your BLE MIDI host (OpenRig, Audio MIDI Setup on macOS, GarageBand on iOS, etc.):
- Status turns green with the host's name, and the ongoing notification "OpenRig BT Midi is on Bluetooth" appears.
- Default layout (Footswitch, A-D on CC 20-23) sends CC 20-23 on channel 1.
- Lights: if the host sends the CC back, the pad stays lit with it.
- Background: press Home, wait 1 minute, return; the link stays up while the notification is active. Tap **Stop** on the notification to end it.
- Reconnect: `adb -s $P shell am force-stop com.askit.btmidicontroller`, reopen; hosts reconnect by Bluetooth name.

## 3. Touch-to-air latency (3 min per setting)

Turn on Settings > Playing > **Send-time readout**, then in two terminals:

```powershell
adb -s $P shell getevent -lt > touches.txt
adb -s $P logcat -c; adb -s $P logcat --pid=(adb -s $P shell pidof com.askit.btmidicontroller) > log.txt
```

Tap pad A about 30 times, spaced out (under 3 taps/sec). Stop both and run:

```powershell
python tools/ble-midi-probe/touch_latency.py touches.txt log.txt
```

## 4. Round-trip latency from a PC (2 min per setting)

```powershell
python tools/ble-midi-probe/probe.py
python tools/ble-midi-probe/probe.py rtt "<name>" -n 300
```

Then enable Settings > Bluetooth > **Echo (latency test)** and run:

```powershell
python tools/ble-midi-probe/probe.py rtt "<name>" -n 300 --echo
```

Repeat with **Low latency** on and off. Turn Echo off afterwards (it resets off on every start).

## 5. Face control

Edit > **+ Add > Motion (face)**, allow the camera, set the range, **Done**, tap the control to switch it on. Settings > **Send-time readout** shows the time from the sensor starting on a picture to its MIDI handed to Bluetooth; Bluetooth's own trip, the host and the smoothing come on top. The same numbers go to the log every 3 seconds:

```powershell
adb -s $P logcat | findstr /C:"face Stats"
```

The tracker against MediaPipe's own, on a computer: `crates/openrig-face/tools/check_against_mediapipe.py` (about 1% of the eye distance apart on 2026-12-28).
