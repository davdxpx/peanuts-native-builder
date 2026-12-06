// Developed by @davdxpx
//! The app menu entry of the Linux AppImage (docs/plan/linux.md): asked once, written only after the yes, following a moved
//! AppImage, and left to an AppImage manager that made an entry of its own.

use base::desktop::*;
use std::fs;
use std::path::{Path, PathBuf};

struct Home {
    dir: PathBuf,
    settings: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("base-menu-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            settings: dir.join("config/settings.json"),
            dir,
        }
    }

    fn menu(&self, appimage: &str) -> Menu {
        let appimage = self.dir.join(appimage);
        fs::create_dir_all(appimage.parent().unwrap()).unwrap();
        fs::write(&appimage, b"ELF").unwrap();
        Menu {
            data_home: self.dir.join("share"),
            appimage,
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// A path as a desktop entry's string value holds it.
fn escaped(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "\\\\")
}

fn line(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_default()
        .to_string()
}

#[test]
fn not_an_appimage_shows_nothing() {
    let h = Home::new("none");
    assert_eq!(state(None, &h.settings), "");
}

#[test]
fn asked_once_and_nothing_written_before_the_yes() {
    let h = Home::new("ask");
    let m = h.menu("Apps/PeanutsBuilder.AppImage");
    assert_eq!(state(Some(&m), &h.settings), "ask");
    follow(&m, &h.settings).unwrap();
    assert!(
        !m.entry().exists() && !m.icon().exists(),
        "no entry without the yes"
    );

    // Not now: kept, not asked again, nothing written
    set(&m, &h.settings, false).unwrap();
    assert_eq!(state(Some(&m), &h.settings), "off");
    follow(&m, &h.settings).unwrap();
    assert!(!m.entry().exists());

    // Settings › App: added, with the icon
    set(&m, &h.settings, true).unwrap();
    assert_eq!(answer(&h.settings), Some(true));
    let text = fs::read_to_string(m.entry()).unwrap();
    assert_eq!(line(&text, "TryExec"), escaped(&m.appimage));
    assert_eq!(line(&text, "Icon"), ID);
    assert_eq!(fs::read(m.icon()).unwrap(), ICON);

    // and removed again, the icon with it; the other settings stay
    set(&m, &h.settings, false).unwrap();
    assert!(!m.entry().exists() && !m.icon().exists());
    assert_eq!(state(Some(&m), &h.settings), "off");
}

#[test]
fn the_entry_follows_a_moved_appimage_only_after_the_yes() {
    let h = Home::new("moved");
    let first = h.menu("Downloads/PeanutsBuilder.AppImage");
    set(&first, &h.settings, true).unwrap();
    let moved = h.menu("Apps/PeanutsBuilder.AppImage");
    follow(&moved, &h.settings).unwrap();
    let text = fs::read_to_string(moved.entry()).unwrap();
    assert_eq!(line(&text, "TryExec"), escaped(&moved.appimage));
    assert_eq!(text, moved.text());

    // with the answer off, a move writes nothing
    let h = Home::new("moved-off");
    let first = h.menu("Downloads/PeanutsBuilder.AppImage");
    set(&first, &h.settings, false).unwrap();
    let moved = h.menu("Apps/PeanutsBuilder.AppImage");
    follow(&moved, &h.settings).unwrap();
    assert!(!moved.entry().exists());
}

#[test]
fn a_managers_entry_means_no_question_and_no_entry() {
    let h = Home::new("managed");
    let m = h.menu("Applications/PeanutsBuilder.AppImage");
    let theirs = m
        .data_home
        .join("applications/appimagekit_0123-PeanutsBuilder.desktop");
    fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    fs::write(
        &theirs,
        format!(
            "[Desktop Entry]\nName=Peanuts Native Builder\nExec={} %U\n",
            m.appimage.display()
        ),
    )
    .unwrap();
    assert!(m.managed());
    assert_eq!(state(Some(&m), &h.settings), "");
    // even with a yes from before, nothing is written
    let mut s = base::Settings::load(&h.settings);
    s.file.insert(KEY.into(), "on".into());
    s.save(&h.settings).unwrap();
    follow(&m, &h.settings).unwrap();
    assert!(!m.entry().exists());
    // another AppImage's entry is not this one's
    let other = h.menu("Applications/Other.AppImage");
    assert!(!other.managed());
}

#[test]
fn the_entry_is_the_one_the_appimage_carries_with_its_path() {
    // installer/linux's entry is what the AppImage carries; the menu's names the AppImage instead of the program in it
    let carried = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../installer/linux/io.github.davdxpx.PeanutsNativeBuilder.desktop"),
    )
    .unwrap();
    let h = Home::new("same");
    let m = h.menu("A $pace/PeanutsBuilder.AppImage");
    let ours = m.text();
    for l in carried
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("Exec="))
    {
        assert!(ours.lines().any(|o| o == l), "{l}");
    }
    assert_eq!(line(&carried, "Exec"), "PeanutsBuilder");
    let exec = line(&ours, "Exec");
    assert!(
        exec.starts_with('"') && exec.contains("A \\\\$pace"),
        "{exec}"
    );
}

#[test]
fn an_entry_of_our_name_without_our_marker_is_left_alone() {
    let h = Home::new("foreign");
    let m = h.menu("Apps/PeanutsBuilder.AppImage");
    let theirs = "[Desktop Entry]\nName=Someone's own\nExec=/opt/other\n";
    fs::create_dir_all(m.entry().parent().unwrap()).unwrap();
    fs::write(m.entry(), theirs).unwrap();
    fs::create_dir_all(m.icon().parent().unwrap()).unwrap();
    fs::write(m.icon(), b"their icon").unwrap();
    assert!(m.foreign() && m.managed());
    assert_eq!(
        state(Some(&m), &h.settings),
        "",
        "nothing asked over someone else's entry"
    );
    assert!(
        set(&m, &h.settings, true).is_err(),
        "add does not overwrite it"
    );
    assert_eq!(fs::read_to_string(m.entry()).unwrap(), theirs);
    set(&m, &h.settings, false).unwrap();
    assert_eq!(
        fs::read_to_string(m.entry()).unwrap(),
        theirs,
        "remove does not delete it"
    );
    assert_eq!(fs::read(m.icon()).unwrap(), b"their icon");
}

#[test]
fn our_marked_entry_is_overwritten_and_removed() {
    let h = Home::new("marked");
    let m = h.menu("Apps/PeanutsBuilder.AppImage");
    set(&m, &h.settings, true).unwrap();
    let text = fs::read_to_string(m.entry()).unwrap();
    assert!(text.lines().any(|l| l == MARKER));
    assert!(!m.foreign());
    // an older entry of ours, pointing elsewhere, is replaced
    fs::write(
        m.entry(),
        format!("[Desktop Entry]\nExec=/old/place\n{MARKER}\n"),
    )
    .unwrap();
    follow(&m, &h.settings).unwrap();
    assert_eq!(fs::read_to_string(m.entry()).unwrap(), m.text());
    set(&m, &h.settings, false).unwrap();
    assert!(!m.entry().exists() && !m.icon().exists());
}
