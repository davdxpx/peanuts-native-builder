// Developed by @davdxpx
//! The QObjects, the C++ part, and gui/qml compiled into the program as Qt resources (`qrc:/qml/`), so no QML folder ships.

use cxx_qt_build::{CxxQtBuilder, QResource, QResources};
use qt_build_utils::QResourceFile;
use std::path::{Path, PathBuf};

fn files(dir: &Path, root: &Path, out: &mut Vec<QResourceFile>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("gui/qml")
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files(&path, root, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("qml" | "svg")
        ) || path.file_name() == Some("qmldir".as_ref())
        {
            let alias = path
                .strip_prefix(root)
                .expect("under gui/qml")
                .to_string_lossy()
                .replace('\\', "/");
            out.push(QResourceFile::new(&path).alias(alias));
        }
    }
}

/// Every QObject's bridge, one file each.
fn objects() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir("src/objects")
        .expect("src/objects")
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

/// The program's resource script: the icon, and the version information with the builder's version (`PNB_VERSION`, as CI
/// gives the release its version; else the crate's).
fn resources() -> String {
    println!("cargo::rerun-if-env-changed=PNB_VERSION");
    println!("cargo::rerun-if-changed=../../launcher/PeanutsBuilder.ico");
    let version = std::env::var("PNB_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION"));
    let version = version.trim();
    let mut parts: Vec<u16> = version.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let numbers = parts
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let icon = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("launcher")
        .join("PeanutsBuilder.ico")
        .to_string_lossy()
        .replace('\\', "\\\\");
    format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Peanuts Native Builder"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "PeanutsBuilder"
            VALUE "LegalCopyright", "Copyright (C) 2026 davdxpx, GPL-3.0-only"
            VALUE "OriginalFilename", "PeanutsBuilder.exe"
            VALUE "ProductName", "Peanuts Native Builder"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    )
}

fn main() {
    // not canonicalized: on Windows that gives a \?\ path, which rcc does not read
    let qml = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("gui")
        .join("qml");
    let mut qrc = Vec::new();
    files(&qml, &qml, &mut qrc);
    println!("cargo::rerun-if-changed={}", qml.display());
    let builder = CxxQtBuilder::new()
        .files(objects())
        .qt_module("Gui")
        .qt_module("Qml")
        .qt_module("Quick")
        .qt_module("Svg")
        .cpp_file("cpp/window.h")
        .cpp_file("cpp/window.cpp")
        .qrc_resources(QResources::new().resource(QResource::new().prefix("/qml").files(qrc)));
    // SAFETY: only adds an include folder and, on Windows, the libraries the title bar and the app id need
    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.include("cpp");
        })
    };
    builder.build();
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        // the program's icon, as 1.2's launcher had it (the installer's uninstall entry shows it), and its name and version in
        // its file properties, which code signing asks for (docs/specs/signing.md)
        let rc =
            PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("PeanutsBuilder.rc");
        std::fs::write(&rc, resources()).expect("the resource script");
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_optional()
            .expect("the icon and the version");
        println!("cargo::rustc-link-lib=dwmapi");
        println!("cargo::rustc-link-lib=shell32");
        println!("cargo::rustc-link-lib=ole32");
    }
}
