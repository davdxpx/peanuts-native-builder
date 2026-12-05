// Developed by @davdxpx
//! What the window waits for from the crates that land beside it. Each seam shows what `pnb-core` already knows and leaves the
//! rest empty, so the pages are complete in look and words while their work arrives.

use crate::{Folder, Kits, MainWindow, Watched};
use pnb_core::{Watched as WatchedFile, watched_file};
use slint::{ComponentHandle, ModelRc, VecModel};

/// Wires every seam.
pub fn wire(ui: &MainWindow) {
    // Settings › Library: the watched folders as watched.json has them; reading them and their words come with `pnb-build`
    let folders: Vec<Folder> = WatchedFile::load(&watched_file())
        .folders
        .into_iter()
        .map(|path| Folder {
            path: path.into(),
            words: Default::default(),
        })
        .collect();
    ui.global::<Watched>()
        .set_folders(ModelRc::new(VecModel::from(folders)));

    // Settings › Kits: what is on this PC, Remove, Import and the downloads question come with `pnb-kits`
    let _ = ui.global::<Kits>();
}
