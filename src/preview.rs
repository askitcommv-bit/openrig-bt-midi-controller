//! Runs OpenRig BT Midi in a desktop window (no Bluetooth), for trying layouts and testing the
//! screens on Windows, macOS or Linux.
//!
//!   cargo run --bin bt-midi-preview -- [--portrait | --tablet]

fn main() -> eframe::Result {
    let size = if std::env::args().any(|a| a == "--portrait") {
        [412.0, 892.0]
    } else if std::env::args().any(|a| a == "--tablet") {
        [1200.0, 750.0]
    } else {
        [892.0, 412.0]
    };
    let data_dir = openrig_bt_midi::platform::data_dir_for("openrig-bt-midi");
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title(format!("OpenRig BT Midi v{}", openrig_bt_midi::version()))
        .with_inner_size(size)
        .with_min_inner_size([360.0, 360.0])
        .with_icon(openrig_bt_midi::ui::window_icon());
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "OpenRig BT Midi",
        options,
        Box::new(move |cc| Ok(Box::new(openrig_bt_midi::ui::App::new(cc, data_dir)))),
    )
}
