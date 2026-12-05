// Developed by @davdxpx
//! After the move from 1.2: the Python builder's folders go, the data folder and the new builder stay.

use pnb_core::update::tidy;
use std::fs;
use std::path::{Path, PathBuf};

fn put(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pnb-core-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_python_builder_goes_and_user_data_stays() {
    let base = scratch("tidy");
    // installed: the data folder sits inside the program folder
    let root = base.join("PeanutsNativeBuilder");
    let data = root.join("data");
    for f in [
        "PeanutsBuilder.exe",
        "VERSION",
        "Qt6Core.dll",
        "tools/adb.exe",
        "env/python.exe",
        "env/Lib/site-packages/PySide6/Qt6Core.dll",
        "gui/peanuts_gui_win.py",
        "gui/qml/Main.qml",
        "upstream/.builder_upstream.json",
        "upstream/dm/games/0100000000010000/game.tsv",
        "data/library.json",
        "data/packer/abc12345/env/python.exe",
        "data/update/state.json",
        "data/update/1.2.2-PeanutsBuilder-Setup-1.2.2.exe",
        "data/update/1.3.0-PeanutsBuilder-Setup-1.3.0.exe",
        "data/update/1.3.1-PeanutsBuilder-Setup-1.3.1.exe.part",
    ] {
        put(&root.join(f));
    }
    // the portable swap's old folder, and a folder that only shares the name
    put(&base.join("PeanutsNativeBuilder.old/PeanutsBuilder.exe"));
    put(&base.join("PeanutsNativeBuilder.older/PeanutsBuilder.exe"));

    let gone = tidy(&root, &data, "1.3.0");
    assert_eq!(gone.len(), 6, "{gone:?}");
    for f in [
        "env",
        "gui",
        "upstream",
        "data/update/1.2.2-PeanutsBuilder-Setup-1.2.2.exe",
        "data/update/1.3.0-PeanutsBuilder-Setup-1.3.0.exe",
    ] {
        assert!(!root.join(f).exists(), "{f}");
    }
    assert!(!base.join("PeanutsNativeBuilder.old").exists());
    for f in [
        "PeanutsBuilder.exe",
        "VERSION",
        "Qt6Core.dll",
        "tools/adb.exe",
        "data/library.json",
        "data/packer/abc12345/env/python.exe",
        "data/update/state.json",
        "data/update/1.3.1-PeanutsBuilder-Setup-1.3.1.exe.part",
    ] {
        assert!(root.join(f).is_file(), "{f}");
    }
    assert!(base.join("PeanutsNativeBuilder.older").exists());

    // a second start finds nothing more
    assert!(tidy(&root, &data, "1.3.0").is_empty());
    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn folders_without_their_mark_stay() {
    let base = scratch("tidy-unmarked");
    let root = base.join("Builder");
    // no VERSION: run from source, nothing in the program folder is touched
    put(&root.join("env/python.exe"));
    put(&root.join("gui/peanuts_gui_win.py"));
    assert!(tidy(&root, &base.join("data"), "1.3.0").is_empty());
    // with VERSION, a gui/ or env/ that is not the 1.2 builder's stays too
    fs::remove_dir_all(&root).unwrap();
    put(&root.join("VERSION"));
    put(&root.join("gui/notes.txt"));
    put(&root.join("env/readme.txt"));
    assert!(tidy(&root, &base.join("data"), "1.3.0").is_empty());
    // the data folder pointed inside env/ keeps env/
    put(&root.join("env/python.exe"));
    assert!(tidy(&root, &root.join("env/data"), "1.3.0").is_empty());
    fs::remove_dir_all(&base).unwrap();
}
