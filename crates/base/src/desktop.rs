// Developed by @davdxpx
//! The app menu entry of the Linux AppImage (docs/plan/linux.md): asked once, kept in the settings as `appMenu`, written only
//! after the user's yes and never when an AppImage manager's entry starts this AppImage already.

use crate::Settings;
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The entry's name, the icon's name and the window's app id.
pub const ID: &str = "io.github.davdxpx.PeanutsNativeBuilder";
/// The settings key of the answer: "on" or "off", missing while not asked.
pub const KEY: &str = "appMenu";
/// The line that marks an entry as the builder's own: only such an entry is overwritten or removed.
pub const MARKER: &str = "X-PeanutsBuilder-Managed=true";
/// The peanut, as the window draws it.
pub const ICON: &[u8] = include_bytes!("../../../gui/qml/art/icon.svg");

/// What the window shows: "" nothing (not an AppImage, or a manager's entry starts it), "ask" the question, "on" or "off".
pub fn state(menu: Option<&Menu>, settings: &Path) -> &'static str {
    match (menu, answer(settings)) {
        (None, _) => "",
        (Some(m), _) if m.managed() => "",
        (Some(_), None) => "ask",
        (Some(_), Some(true)) => "on",
        (Some(_), Some(false)) => "off",
    }
}

/// The user's answer: Some(true) add, Some(false) not now or removed, None not asked yet.
pub fn answer(settings: &Path) -> Option<bool> {
    match Settings::load(settings).file.get(KEY) {
        Some(Value::String(s)) if s == "on" => Some(true),
        Some(Value::String(s)) if s == "off" => Some(false),
        _ => None,
    }
}

/// Keeps the answer, then adds or removes the entry to match it.
pub fn set(menu: &Menu, settings: &Path, on: bool) -> io::Result<()> {
    let mut s = Settings::load(settings);
    s.file.insert(
        KEY.into(),
        Value::String(if on { "on" } else { "off" }.into()),
    );
    s.save(settings)?;
    if on { menu.add() } else { menu.remove() }
}

/// At the start: with the yes kept, the entry is written again when it does not name this AppImage where it is now.
pub fn follow(menu: &Menu, settings: &Path) -> io::Result<()> {
    if state(Some(menu), settings) != "on" {
        return Ok(());
    }
    if fs::read_to_string(menu.entry()).ok().as_deref() == Some(menu.text().as_str())
        && menu.icon().is_file()
    {
        return Ok(());
    }
    menu.add()
}

/// The menu of one AppImage: where its entry and icon go (`data_home` is `$XDG_DATA_HOME`).
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub data_home: PathBuf,
    pub appimage: PathBuf,
}

impl Menu {
    /// The AppImage this builder runs from (`APPIMAGE`, which the AppImage's runtime sets), with the user's `$XDG_DATA_HOME`.
    pub fn for_builder() -> Option<Self> {
        Some(Self {
            data_home: crate::xdg_dir(&crate::env_var, "XDG_DATA_HOME", ".local/share"),
            appimage: crate::update::appimage()?,
        })
    }

    pub fn entry(&self) -> PathBuf {
        self.data_home
            .join("applications")
            .join(format!("{ID}.desktop"))
    }

    pub fn icon(&self) -> PathBuf {
        self.data_home
            .join("icons/hicolor/scalable/apps")
            .join(format!("{ID}.svg"))
    }

    /// Whether an entry with our name is there without our marker: someone else's, which the builder leaves alone.
    pub fn foreign(&self) -> bool {
        fs::read_to_string(self.entry()).is_ok_and(|text| !text.lines().any(|l| l == MARKER))
    }

    /// Whether another menu entry starts this AppImage already (one an AppImage manager wrote), or one not ours has our name.
    pub fn managed(&self) -> bool {
        if self.foreign() {
            return true;
        }
        let path = self.appimage.to_string_lossy();
        let ours = self.entry();
        fs::read_dir(self.data_home.join("applications"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path() != ours && e.path().extension().is_some_and(|x| x == "desktop"))
            .any(|e| {
                fs::read_to_string(e.path()).is_ok_and(|text| {
                    text.lines().any(|l| {
                        l.strip_prefix("Exec=")
                            .is_some_and(|raw| matches_exec(raw, &path))
                    })
                })
            })
    }

    /// The entry, naming the AppImage where it is.
    pub fn text(&self) -> String {
        let path = self.appimage.to_string_lossy();
        format!(
            "[Desktop Entry]\nType=Application\nName=Peanuts Native Builder\n\
             Comment=Builds Peanuts Native packs and looks after the devices that play them\n\
             Exec={}\nTryExec={}\nIcon={ID}\nTerminal=false\nCategories=Game;\nStartupWMClass=PeanutsBuilder\n{MARKER}\n",
            exec_arg(&path),
            escape(&path)
        )
    }

    /// Writes the entry and the icon; an entry of our name that is not ours stays as it is.
    pub fn add(&self) -> io::Result<()> {
        if self.foreign() {
            return Err(io::Error::other(
                "a menu entry of that name is someone else's",
            ));
        }
        if self.appimage.to_string_lossy().contains(['\n', '\r']) {
            return Err(io::Error::other(
                "the AppImage's path cannot stand in a menu entry",
            ));
        }
        let text = self.text();
        for (path, bytes) in [(self.icon(), ICON), (self.entry(), text.as_bytes())] {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(&path, bytes)?;
        }
        Ok(())
    }

    /// Takes our entry and the icon away; ones that are not there are fine, and an entry that is not ours stays with its icon.
    pub fn remove(&self) -> io::Result<()> {
        if self.foreign() {
            return Ok(());
        }
        for path in [self.entry(), self.icon()] {
            if let Err(e) = fs::remove_file(&path)
                && e.kind() != io::ErrorKind::NotFound
            {
                return Err(e);
            }
        }
        Ok(())
    }
}

/// A string value of a desktop entry: a backslash is written twice.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
}

/// One quoted argument of `Exec`: `"`, `` ` ``, `$` and `\` escaped inside the quotes, `%` doubled, then escaped as a string value.
fn exec_arg(path: &str) -> String {
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    escape(&quoted)
}

fn matches_exec(raw: &str, path: &str) -> bool {
    first_exec_arg(raw).is_some_and(|exe| exe == path) || raw_windows_exec_arg(raw, path)
}

#[cfg(windows)]
fn raw_windows_exec_arg(raw: &str, path: &str) -> bool {
    let trimmed = raw.trim_start();
    let token = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()
    } else {
        trimmed.split_whitespace().next()
    };
    token.is_some_and(|exe| exe == path)
}

#[cfg(not(windows))]
fn raw_windows_exec_arg(_raw: &str, _path: &str) -> bool {
    false
}

/// First executable token of a desktop entry's `Exec=` value (reversing string escaping, quotes, and `%%`).
fn first_exec_arg(raw: &str) -> Option<String> {
    let mut chars = raw.trim_start().chars().peekable();
    chars.peek()?;
    let mut out = String::new();
    let mut in_quotes = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\\') => {
                    // desktop-entry string escaping doubles backslashes before exec quoting runs
                    if in_quotes && let Some(&next) = chars.peek() {
                        if matches!(next, '"' | '`' | '$' | '\\') {
                            out.push(chars.next().unwrap());
                        } else {
                            out.push('\\');
                        }
                    } else if let Some(&next) = chars.peek() {
                        if matches!(
                            next,
                            ' ' | '\t'
                                | '"'
                                | '\''
                                | '\\'
                                | '>'
                                | '<'
                                | '~'
                                | '|'
                                | '&'
                                | ';'
                                | '$'
                                | '*'
                                | '?'
                                | '#'
                                | '('
                                | ')'
                                | '`'
                        ) {
                            out.push(chars.next().unwrap());
                        } else {
                            out.push('\\');
                        }
                    } else {
                        out.push('\\');
                    }
                }
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => break,
            },
            '"' => in_quotes = !in_quotes,
            '%' if chars.peek() == Some(&'%') => {
                chars.next();
                out.push('%');
            }
            ' ' | '\t' if !in_quotes => break,
            other => out.push(other),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_quotes_spaces_and_specials() {
        assert_eq!(exec_arg("/home/a b/P.AppImage"), "\"/home/a b/P.AppImage\"");
        assert_eq!(exec_arg("/x/$y`z\"%"), "\"/x/\\\\$y\\\\`z\\\\\"%%\"");
        assert_eq!(exec_arg("/x\\y"), "\"/x\\\\\\\\y\"");
        assert_eq!(escape("/x\\y"), "/x\\\\y");
    }

    #[test]
    fn first_exec_arg_matches_exact_executable() {
        assert_eq!(
            first_exec_arg(&exec_arg("/opt/Peanuts.AppImage")).as_deref(),
            Some("/opt/Peanuts.AppImage")
        );
        assert_ne!(
            first_exec_arg("\"/opt/Peanuts.AppImage.bak\" %U").as_deref(),
            Some("/opt/Peanuts.AppImage")
        );
        assert_eq!(
            first_exec_arg("\"/home/a b/Peanuts.AppImage\" --flag").as_deref(),
            Some("/home/a b/Peanuts.AppImage")
        );
        assert_eq!(
            first_exec_arg("/home/a\\sb/Peanuts.AppImage").as_deref(),
            Some("/home/a b/Peanuts.AppImage")
        );
        assert_eq!(
            first_exec_arg(&exec_arg("/x/$y`z\"%")).as_deref(),
            Some("/x/$y`z\"%")
        );
        assert_eq!(first_exec_arg(&exec_arg("/x\\y")).as_deref(), Some("/x\\y"));
    }
}
