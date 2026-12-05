// Developed by @davdxpx
//! The QObjects the QML of gui/qml reads, with the names 1.2's Python gave them (builder_app.Backend and the objects it holds). They
//! keep no logic: what they show comes from `crate::window`, which drives the crates.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    // ---- What C++ does for the Rust side ----
    unsafe extern "C++" {
        include!("window.h");
        /// The window; its exit code.
        fn run_window() -> i32;
        /// The pictures of every page, drawn offscreen into the folder; the exit code.
        fn draw_pictures(folder: &QString) -> i32;
        /// Whether Windows shows apps dark (Qt's colour scheme).
        fn system_dark() -> bool;
        /// Qt's colour scheme for the window's own parts (title bar, pickers): 0 follows the system, 1 light, 2 dark.
        fn set_color_scheme(scheme: i32);
        /// Windows' "Show animations" setting.
        fn system_animations() -> bool;
        /// Opens a link or a folder with the system.
        fn open_url(url: &QString);
        /// The user's Downloads folder.
        fn downloads_folder() -> QString;
        /// Puts text on the clipboard.
        fn copy_text(text: &QString);
    }

    // ---- What Rust does for C++ ----
    extern "Rust" {
        /// The window is up: the objects start their work.
        fn window_ready(backend: Pin<&mut Backend>);
        /// The window closed: what runs is put away for the next start.
        fn window_closed(backend: Pin<&mut Backend>);
        /// Takes in what the builder's threads did (every 80 ms).
        fn drain(backend: Pin<&mut Backend>);
        /// Windows switched between light and dark.
        fn look_again(backend: Pin<&mut Backend>);
        /// The picture file a cover key names ("" for none): the chosen game's, a row of the list's, a title ID's, `shelf:<app>`.
        fn cover_file(key: &QString) -> QString;
        /// The pages the pictures show.
        fn picture_pages() -> QStringList;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(QString, state)]
        #[qproperty(QMap_QString_QVariant, game)]
        #[qproperty(QMap_QString_QVariant, problem)]
        #[qproperty(QMap_QString_QVariant, result)]
        #[qproperty(QMap_QString_QVariant, options)]
        #[qproperty(QMap_QString_QVariant, prefs)]
        #[qproperty(QMap_QString_QVariant, tools)]
        #[qproperty(QMap_QString_QVariant, profiles)]
        #[qproperty(QMap_QString_QVariant, devices)]
        #[qproperty(QString, busy)]
        #[qproperty(QMap_QString_QVariant, more)]
        #[qproperty(QMap_QString_QVariant, progress)]
        #[qproperty(bool, dark)]
        #[qproperty(bool, reduced)]
        #[qproperty(QString, builder_version)]
        #[qproperty(QString, keys_file)]
        #[qproperty(QString, version)]
        #[qproperty(*mut Log, log)]
        #[qproperty(*mut BuildQueue, up_next)]
        #[qproperty(*mut Library, library)]
        #[qproperty(*mut Storage, storage)]
        #[qproperty(*mut Updates, updates)]
        #[qproperty(*mut Hub, hub)]
        #[qproperty(*mut Watch, watch)]
        #[qproperty(*mut Saves, saves)]
        #[qproperty(*mut Reports, reports)]
        #[qproperty(*mut Watched, watched)]
        #[qproperty(*mut Setup, setup)]
        type Backend = super::BackendRust;

        #[qsignal]
        fn more_wanted(self: Pin<&mut Backend>);
        #[qsignal]
        fn toast(self: Pin<&mut Backend>, text: QString);
        #[qsignal]
        fn finished(self: Pin<&mut Backend>);
        #[qsignal]
        fn pack_built(self: Pin<&mut Backend>, game: QMap_QString_QVariant);
        /// The self-update runs: the window closes.
        #[qsignal]
        fn leave_wanted(self: Pin<&mut Backend>);
        #[qsignal]
        fn look_changed(self: Pin<&mut Backend>);

        #[qinvokable]
        fn set_pref(self: Pin<&mut Backend>, name: QString, value: QVariant);
        #[qinvokable]
        fn set_option(self: Pin<&mut Backend>, name: QString, value: QVariant);
        #[qinvokable]
        fn open(self: Pin<&mut Backend>, link: QString);
        #[qinvokable]
        fn choose_keys(self: Pin<&mut Backend>, url: QVariant);
        #[qinvokable]
        fn choose_output(self: Pin<&mut Backend>, url: QVariant);
        #[qinvokable]
        fn copy_log(self: Pin<&mut Backend>);
        #[qinvokable]
        fn add_files(self: Pin<&mut Backend>, urls: QList_QVariant);
        #[qinvokable]
        fn add_more(self: Pin<&mut Backend>, urls: QList_QVariant);
        #[qinvokable]
        fn add_found(self: Pin<&mut Backend>);
        #[qinvokable]
        fn remove_file(self: Pin<&mut Backend>, file: QString);
        #[qinvokable]
        fn clear_game(self: Pin<&mut Backend>);
        #[qinvokable]
        fn build(self: Pin<&mut Backend>);
        #[qinvokable]
        fn stop(self: Pin<&mut Backend>);
        #[qinvokable]
        fn stop_now(self: Pin<&mut Backend>);
        #[qinvokable]
        fn check_files(self: Pin<&mut Backend>);
        #[qinvokable]
        fn export_to(self: Pin<&mut Backend>, url: QVariant);
        #[qinvokable]
        fn open_output(self: Pin<&mut Backend>);
        #[qinvokable]
        fn update_profiles(self: Pin<&mut Backend>);
        #[qinvokable]
        fn check_tools(self: Pin<&mut Backend>);
        #[qinvokable]
        fn find_devices(self: Pin<&mut Backend>);
    }

    // ---- The lists the QML shows as models ----
    #[auto_cxx_name]
    extern "RustQt" {
        /// What the tools print: roles line and tone.
        #[qobject]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        type Log = super::LogRust;

        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &Log, parent: &QModelIndex) -> i32;
        #[cxx_override]
        fn data(self: &Log, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &Log) -> QHash_i32_QByteArray;
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut Log>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut Log>);

        /// The Tasks list: role entry, a map.
        #[qobject]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        type Entries = super::EntriesRust;

        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &Entries, parent: &QModelIndex) -> i32;
        #[cxx_override]
        fn data(self: &Entries, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &Entries) -> QHash_i32_QByteArray;
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut Entries>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut Entries>);

        /// A device's live log (Devices tab): roles line and tone.
        #[qobject]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        type LiveLines = super::LiveLinesRust;

        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &LiveLines, parent: &QModelIndex) -> i32;
        #[cxx_override]
        fn data(self: &LiveLines, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &LiveLines) -> QHash_i32_QByteArray;
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut LiveLines>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut LiveLines>);
    }

    // ---- The objects backend holds ----
    #[auto_cxx_name]
    extern "RustQt" {
        /// Tasks (build_queue.BuildQueue).
        #[qobject]
        #[qproperty(*mut Entries, model)]
        #[qproperty(i32, waiting)]
        #[qproperty(i32, finished_count)]
        #[qproperty(bool, is_running)]
        #[qproperty(i32, restored_count)]
        #[qproperty(QMap_QString_QVariant, summary_card)]
        #[qproperty(QString, building)]
        #[qproperty(QMap_QString_QVariant, plan_sheet)]
        type BuildQueue = super::BuildQueueRust;

        #[qsignal]
        fn changed(self: Pin<&mut BuildQueue>);
        #[qsignal]
        fn plan_changed(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn add_current(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn move_up(self: Pin<&mut BuildQueue>, id: QString);
        #[qinvokable]
        fn move_down(self: Pin<&mut BuildQueue>, id: QString);
        #[qinvokable]
        fn remove(self: Pin<&mut BuildQueue>, id: QString);
        #[qinvokable]
        fn clear_finished(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn clear_waiting(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn dismiss_summary(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn open_entry(self: Pin<&mut BuildQueue>, id: QString);
        #[qinvokable]
        fn add_to(self: Pin<&mut BuildQueue>, id: QString);
        #[qinvokable]
        fn start(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn stop_all(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn stop_task(self: Pin<&mut BuildQueue>, id: QString);
        #[qinvokable]
        fn bring(self: Pin<&mut BuildQueue>, serials: QList_QVariant);
        #[qinvokable]
        fn bring_all(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn tick(self: Pin<&mut BuildQueue>, key: QString, on: bool);
        #[qinvokable]
        fn close_plan(self: Pin<&mut BuildQueue>);
        #[qinvokable]
        fn start_plan(self: Pin<&mut BuildQueue>);

        /// Library (library.Library).
        #[qobject]
        #[qproperty(QString, busy)]
        #[qproperty(*mut Moves, moves)]
        #[qproperty(QMap_QString_QVariant, copying)]
        #[qproperty(QList_QVariant, packs)]
        type Library = super::LibraryRust;

        #[qinvokable]
        fn add(self: Pin<&mut Library>, game: QMap_QString_QVariant);
        #[qinvokable]
        fn refresh(self: Pin<&mut Library>);
        #[qinvokable]
        fn copy_to_phone(self: Pin<&mut Library>, id: QString);
        #[qinvokable]
        fn export_to(self: Pin<&mut Library>, id: QString, url: QVariant);
        #[qinvokable]
        fn show_folder(self: Pin<&mut Library>, id: QString);
        #[qinvokable]
        fn build_again(self: Pin<&mut Library>, id: QString) -> QList_QVariant;
        #[qinvokable]
        fn remove(self: Pin<&mut Library>, id: QString, delete: bool);

        /// Move to the PC (library.Moves).
        #[qobject]
        #[qproperty(QMap_QString_QVariant, state)]
        type Moves = super::MovesRust;

        #[qsignal]
        fn changed(self: Pin<&mut Moves>);
        #[qinvokable]
        fn start(
            self: Pin<&mut Moves>,
            serial: QString,
            name: QString,
            app: QString,
            games: QList_QVariant,
        );
        #[qinvokable]
        fn answer(self: Pin<&mut Moves>, remove: bool);

        /// Tools › Storage (storage.Storage).
        #[qobject]
        #[qproperty(QString, state)]
        #[qproperty(QMap_QString_QVariant, summary)]
        #[qproperty(QMap_QString_QVariant, progress)]
        #[qproperty(QMap_QString_QVariant, result)]
        #[qproperty(bool, blocked)]
        type Storage = super::StorageRust;

        #[qsignal]
        fn changed(self: Pin<&mut Storage>);
        #[qinvokable]
        fn count(self: Pin<&mut Storage>);
        #[qinvokable]
        fn plan(self: Pin<&mut Storage>, all: bool) -> QMap_QString_QVariant;
        #[qinvokable]
        fn remove(self: Pin<&mut Storage>, keys: QList_QVariant);
        #[qinvokable]
        fn stop(self: Pin<&mut Storage>);

        /// The self-update (selfupdate.Updates).
        #[qobject]
        #[qproperty(QString, state)]
        #[qproperty(QMap_QString_QVariant, release)]
        #[qproperty(QString, message)]
        #[qproperty(bool, on_start)]
        #[qproperty(bool, shown)]
        #[qproperty(bool, building)]
        #[qproperty(QMap_QString_QVariant, progress)]
        #[qproperty(QString, last)]
        type Updates = super::UpdatesRust;

        #[qsignal]
        fn changed(self: Pin<&mut Updates>);
        #[qsignal]
        fn leave(self: Pin<&mut Updates>);
        #[qinvokable]
        fn check(self: Pin<&mut Updates>);
        #[qinvokable]
        fn set_on_start(self: Pin<&mut Updates>, on: bool);
        #[qinvokable]
        fn dismiss(self: Pin<&mut Updates>);
        #[qinvokable]
        fn whats_new(self: Pin<&mut Updates>);
        #[qinvokable]
        fn update(self: Pin<&mut Updates>);
        #[qinvokable]
        fn cancel(self: Pin<&mut Updates>);

        /// The devices (devices.Hub).
        #[qobject]
        #[qproperty(QList_QVariant, cards)]
        #[qproperty(QMap_QString_QVariant, panel)]
        #[qproperty(QString, busy)]
        type Hub = super::HubRust;

        #[qsignal]
        fn arrived(self: Pin<&mut Hub>);
        #[qsignal]
        fn device_ready(self: Pin<&mut Hub>, serial: QString, transport: QString, name: QString);
        #[qsignal]
        fn found(self: Pin<&mut Hub>, serial: QString);
        #[qsignal]
        fn settled(self: Pin<&mut Hub>, serial: QString, transport: QString, name: QString);
        #[qsignal]
        fn paired(self: Pin<&mut Hub>, ok: bool);
        #[qinvokable]
        fn set_findings(self: Pin<&mut Hub>, serial: QString, findings: QMap_QString_QVariant);
        #[qinvokable]
        fn close_panel(self: Pin<&mut Hub>);
        #[qinvokable]
        fn rename(self: Pin<&mut Hub>, serial: QString, name: QString);
        #[qinvokable]
        fn forget(self: Pin<&mut Hub>, serial: QString);
        #[qinvokable]
        fn choose_app(self: Pin<&mut Hub>, serial: QString, package: QString);
        #[qinvokable]
        fn open_app(self: Pin<&mut Hub>, serial: QString);
        #[qinvokable]
        fn pair(self: Pin<&mut Hub>, address: QString, code: QString);

        /// A device's inventory (inventory.Watch).
        #[qobject]
        type Watch = super::WatchRust;

        #[qinvokable]
        fn look(self: Pin<&mut Watch>, serial: QString, transport: QString, name: QString);
        #[qinvokable]
        fn look_again(self: Pin<&mut Watch>, serial: QString);
        #[qinvokable]
        fn clean_up(self: Pin<&mut Watch>, serial: QString, paths: QList_QVariant);

        /// Saves (saves.Saves).
        #[qobject]
        #[qproperty(QMap_QString_QVariant, summary)]
        #[qproperty(QString, busy)]
        #[qproperty(QMap_QString_QVariant, offer)]
        type Saves = super::SavesRust;

        #[qsignal]
        fn changed(self: Pin<&mut Saves>);
        #[qinvokable]
        fn settled(self: Pin<&mut Saves>, serial: QString, transport: QString, name: QString);
        #[qinvokable]
        fn carry_on(self: Pin<&mut Saves>, ident: QString);
        #[qinvokable]
        fn count(self: Pin<&mut Saves>);
        #[qinvokable]
        fn for_game(
            self: Pin<&mut Saves>,
            serial: QString,
            title_id: QString,
        ) -> QMap_QString_QVariant;
        #[qinvokable]
        fn ask(
            self: Pin<&mut Saves>,
            serial: QString,
            title_id: QString,
            ident: QString,
            name: QString,
        ) -> QString;
        #[qinvokable]
        fn put(self: Pin<&mut Saves>, serial: QString, title_id: QString, ident: QString);

        /// Problem reports and the live log (reports.Reports).
        #[qobject]
        #[qproperty(QMap_QString_QVariant, stops)]
        #[qproperty(QMap_QString_QVariant, report)]
        #[qproperty(*mut LiveLines, live)]
        #[qproperty(QMap_QString_QVariant, live_state)]
        #[qproperty(QString, watching)]
        type Reports = super::ReportsRust;

        #[qinvokable]
        fn fetch(self: Pin<&mut Reports>, serial: QString, transport: QString, name: QString);
        #[qinvokable]
        fn make(self: Pin<&mut Reports>, serial: QString, words: QString);
        #[qinvokable]
        fn copy_text(self: Pin<&mut Reports>);
        #[qinvokable]
        fn open_folder(self: Pin<&mut Reports>);
        #[qinvokable]
        fn close_report(self: Pin<&mut Reports>);
        #[qinvokable]
        fn pause_live(self: Pin<&mut Reports>, paused: bool);
        #[qinvokable]
        fn clear_live(self: Pin<&mut Reports>);
        #[qinvokable]
        fn save_live(self: Pin<&mut Reports>, url: QVariant);

        /// Watched folders (watched.Watched).
        #[qobject]
        #[qproperty(QMap_QString_QVariant, notice)]
        #[qproperty(QList_QVariant, folders)]
        type Watched = super::WatchedRust;

        #[qsignal]
        fn changed(self: Pin<&mut Watched>);
        #[qinvokable]
        fn read(self: Pin<&mut Watched>);
        #[qinvokable]
        fn add_folder(self: Pin<&mut Watched>, url: QVariant);
        #[qinvokable]
        fn watch_downloads(self: Pin<&mut Watched>);
        #[qinvokable]
        fn remove_folder(self: Pin<&mut Watched>, path: QString);
        #[qinvokable]
        fn dismiss(self: Pin<&mut Watched>);
        #[qinvokable]
        fn build_and_copy(self: Pin<&mut Watched>);
        #[qinvokable]
        fn build(self: Pin<&mut Watched>);

        /// Set up a device (setup.Setup).
        #[qobject]
        #[qproperty(QMap_QString_QVariant, sheet)]
        #[qproperty(QMap_QString_QVariant, updating)]
        type Setup = super::SetupRust;

        #[qsignal]
        fn changed(self: Pin<&mut Setup>);
        #[qinvokable]
        fn open(self: Pin<&mut Setup>, serial: QString);
        #[qinvokable]
        fn close(self: Pin<&mut Setup>);
        #[qinvokable]
        fn retry(self: Pin<&mut Setup>);
        #[qinvokable]
        fn pick(self: Pin<&mut Setup>, key: QString);
        #[qinvokable]
        fn tick(self: Pin<&mut Setup>, key: QString, on: bool);
        #[qinvokable]
        fn next(self: Pin<&mut Setup>);
        #[qinvokable]
        fn update(self: Pin<&mut Setup>, serial: QString);
    }

    impl cxx_qt::Threading for Backend {}
}

use crate::window::{
    BackendRust, BuildQueueRust, EntriesRust, HubRust, LibraryRust, LiveLinesRust, LogRust,
    MovesRust, ReportsRust, SavesRust, SetupRust, StorageRust, UpdatesRust, WatchRust, WatchedRust,
};
use crate::window::{cover_file, drain, look_again, picture_pages, window_closed, window_ready};
