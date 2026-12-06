// Developed by @davdxpx
//! Peanuts Native Builder: the QML window of gui/qml, run by Qt from Rust.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app::qobject;

fn main() {
    // `--pictures <folder>`: every page drawn offscreen into the folder (docs/rust-preview), with QT_QPA_PLATFORM=offscreen
    let args: Vec<String> = std::env::args().collect();
    // `--check-release [url]`: whether this builder takes the release.json at url (the latest release's when none), checked
    // as its self-update checks it, signature with the keys it carries first (docs/specs/signing.md); words on stderr, exit 0
    // when taken
    if let Some(i) = args.iter().position(|a| a == "--check-release") {
        let url = args.get(i + 1).map_or(base::update::LATEST, String::as_str);
        let got = base::update::fetch_release(url, &base::signature::update_keys());
        match &got {
            Ok(r) => eprintln!(
                "taken: builder {}, based on Peanuts Native {}",
                r.builder, r.peanuts
            ),
            Err(e) => eprintln!("{e}"),
        }
        std::process::exit(i32::from(got.is_err()));
    }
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
