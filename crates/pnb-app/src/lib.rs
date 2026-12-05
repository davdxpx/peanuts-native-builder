// Developed by @davdxpx
//! The window, in the Peanuts look. The pages show what the other crates know; until a crate lands, a page reads `pnb-core` and the
//! rest waits behind a seam (`seams.rs`).

slint::include_modules!();

pub mod seams;
mod system;

use pnb_core::{Settings, settings_file};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

pub const RELEASES_URL: &str = "https://github.com/davdxpx/peanuts-native-builder/releases";
pub const PROJECT_URL: &str = "https://github.com/igawa6/peanuts-native";

/// The window with everything wired. `settings` is where the settings are kept (`~/.peanuts_builder_win.json`).
pub fn window(settings: &Path) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    let prefs = Rc::new(RefCell::new(Settings::load(settings)));
    let app = ui.global::<App>();
    app.set_builder_version(pnb_core::builder_version(&pnb_core::app_root()).into());

    ui.global::<Look>().on_initial(|name| initial(&name).into());
    show_prefs(&ui, &prefs.borrow());
    let (weak, file, kept) = (ui.as_weak(), settings.to_path_buf(), prefs.clone());
    ui.global::<Prefs>().on_set(move |name, value| {
        let mut s = kept.borrow_mut();
        if let Some(field) = pref(&mut s, &name) {
            *field = value.to_string();
        }
        // as 1.2: a setting that cannot be written is still used until the window closes
        let _ = s.save(&file);
        if let Some(ui) = weak.upgrade() {
            show_prefs(&ui, &s);
        }
    });
    ui.global::<Prefs>().on_open(|link| {
        system::open(if link == "releases" {
            RELEASES_URL
        } else {
            PROJECT_URL
        });
    });

    // the peanuts a click cracks, each gone once it came back
    let cracks = Rc::new(VecModel::<Crack>::default());
    ui.global::<Drift>()
        .set_cracks(ModelRc::from(cracks.clone()));
    ui.global::<Drift>().on_crack(move |x, y, tilt, born| {
        cracks.push(Crack { x, y, tilt, born });
        let cracks = cracks.clone();
        Timer::single_shot(Duration::from_millis(5100), move || {
            if cracks.row_count() > 0 {
                cracks.remove(0);
            }
        });
    });

    seams::wire(&ui);
    Ok(ui)
}

/// Runs the window until it is closed, at the size it had last time, and keeps that size for the next start.
pub fn run() -> Result<(), slint::PlatformError> {
    let file = settings_file();
    let ui = window(&file)?;
    let saved: Vec<f32> = Settings::load(&file)
        .window
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    if let [w, h, max] = saved[..]
        && w >= 900.0
        && h >= 600.0
    {
        ui.window().set_size(slint::LogicalSize::new(w, h));
        ui.window().set_maximized(max == 1.0);
    }
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            let w = ui.window();
            let size = w.size().to_logical(w.scale_factor());
            let mut s = Settings::load(&file);
            // a maximized window keeps the size it had before
            if w.is_maximized() {
                let old: Vec<&str> = s.window.split(',').collect();
                let (ow, oh) = (
                    old.first().copied().unwrap_or("1280"),
                    old.get(1).copied().unwrap_or("840"),
                );
                s.window = format!("{ow},{oh},1");
            } else {
                s.window = format!("{},{},0", size.width.round(), size.height.round());
            }
            let _ = s.save(&file);
        }
        slint::CloseRequestResponse::HideWindow
    });

    // what Windows says about the window and the look, asked once a second
    let weak = ui.as_weak();
    let watch = Timer::default();
    watch.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Drift>()
                .set_active(system::in_front(ui.window()));
            let p = ui.global::<Prefs>();
            show_look(&ui, &p.get_theme(), &p.get_motion());
        }
    });
    ui.show()?;
    system::colour_title_bar(
        ui.window(),
        ui.global::<Look>().get_bg(),
        ui.global::<Look>().get_text(),
    );
    slint::run_event_loop()?;
    ui.hide()
}

/// The field of the setting 1.2 names `name`.
fn pref<'a>(s: &'a mut Settings, name: &str) -> Option<&'a mut String> {
    Some(match name {
        "theme" => &mut s.theme,
        "motion" => &mut s.motion,
        "keys" => &mut s.keys,
        "output" => &mut s.output,
        "jobs" => &mut s.jobs,
        "onConnect" => &mut s.on_connect,
        "backupSaves" => &mut s.backup_saves,
        "continueSaves" => &mut s.continue_saves,
        "liveLog" => &mut s.live_log,
        _ => return None,
    })
}

fn show_prefs(ui: &MainWindow, s: &Settings) {
    let p = ui.global::<Prefs>();
    let theme = if ["System", "Light", "Dark"].contains(&s.theme.as_str()) {
        &s.theme
    } else {
        "System"
    };
    p.set_theme(theme.into());
    p.set_motion(s.motion.as_str().into());
    p.set_on_connect(s.on_connect.as_str().into());
    p.set_backup_saves(s.backup_saves.as_str().into());
    p.set_continue_saves(s.continue_saves.as_str().into());
    p.set_live_log(s.live_log.as_str().into());
    p.set_jobs(s.jobs.as_str().into());
    p.set_output(s.output.as_str().into());
    p.set_keys_file(keys_file(&s.keys));
    show_look(ui, theme, &s.motion);
}

fn show_look(ui: &MainWindow, theme: &str, motion: &str) {
    let look = ui.global::<Look>();
    let dark = match theme {
        "Dark" => true,
        "Light" => false,
        _ => system::dark(ui.window()),
    };
    let still = motion == "Reduced" || !system::animations();
    if look.get_dark() != dark {
        look.set_dark(dark);
        system::colour_title_bar(ui.window(), look.get_bg(), look.get_text());
    }
    look.set_still(still);
}

/// The prod.keys in use: the chosen one while it is there, else `NX_KEYS` or `~/.switch/prod.keys` when that is there (as 1.2).
fn keys_file(saved: &str) -> SharedString {
    if !saved.is_empty() && Path::new(saved).is_file() {
        return saved.into();
    }
    let found = std::env::var("NX_KEYS")
        .ok()
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| pnb_core::home().join(".switch").join("prod.keys"));
    if found.is_file() {
        found.to_string_lossy().as_ref().into()
    } else {
        SharedString::new()
    }
}

/// The first letter of a name, as a capital; "?" for no name.
fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map_or("?".into(), |c| c.to_uppercase().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_of_the_window_has_its_field() {
        let mut s = Settings::default();
        for name in [
            "theme",
            "motion",
            "keys",
            "output",
            "jobs",
            "onConnect",
            "backupSaves",
            "continueSaves",
            "liveLog",
        ] {
            *pref(&mut s, name).unwrap() = format!("{name}!");
        }
        assert_eq!(
            (s.on_connect.as_str(), s.live_log.as_str()),
            ("onConnect!", "liveLog!")
        );
        assert_eq!(
            (initial(" ökami"), initial("")),
            ("Ö".to_string(), "?".to_string())
        );
        assert!(
            pref(&mut s, "window").is_none(),
            "the window's size is kept by the window, not by Settings"
        );
    }
}
