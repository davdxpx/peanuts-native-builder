// Developed by @davdxpx
//! Peanuts Native Builder: the QML window of gui/qml, run by Qt from Rust.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app::qobject;

fn main() {
    // `--pictures <folder>`: every page drawn offscreen into the folder (docs/rust-preview), with QT_QPA_PLATFORM=offscreen
    let args: Vec<String> = std::env::args().collect();
    let code = match args.iter().position(|a| a == "--pictures") {
        Some(i) => qobject::draw_pictures(
            &args
                .get(i + 1)
                .map(String::as_str)
                .unwrap_or("pictures")
                .into(),
        ),
        None => qobject::run_window(),
    };
    std::process::exit(code);
}
