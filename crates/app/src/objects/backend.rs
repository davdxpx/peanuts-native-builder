// Developed by @davdxpx
//! `Backend`, as 1.2's QML reads it.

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
        /// Whether the system shows apps dark (Qt's colour scheme).
        fn system_dark() -> bool;
        /// Qt's colour scheme for the window's own parts (title bar, pickers): 0 follows the system, 1 light, 2 dark.
        fn set_color_scheme(scheme: i32);
        /// The system's animation setting: Windows' "Show animations", GNOME's enable-animations on Linux.
        fn system_animations() -> bool;
        /// Opens a link or a folder with the system.
        fn open_url(url: &QString);
        /// The user's Downloads folder.
        fn downloads_folder() -> QString;
        /// Puts text on the clipboard.
        fn copy_text(text: &QString);
        /// Work runs or not: its progress on the taskbar button (below 0: no count); the PC stays awake meanwhile.
        fn show_run(runs: bool, fraction: f64);
        /// The session card as a PNG at `file`, on the clipboard for "".
        fn put_session_card(facts: &QMap_QString_QVariant, device: bool, file: &QString) -> bool;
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
        /// What the session card of `<serial>/<session>` says.
        fn session_facts(key: &QString) -> QMap_QString_QVariant;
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
        /// The kit-download question's words while it is asked, "" otherwise (KitsSheet.qml).
        #[qproperty(QString, kits_question)]
        /// The Linux AppImage's app menu entry (docs/plan/linux.md): "" not offered, "ask" the question, "on", "off".
        #[qproperty(QString, app_menu)]
        #[qproperty(*mut QObject, log)]
        #[qproperty(*mut QObject, up_next)]
        #[qproperty(*mut QObject, library)]
        #[qproperty(*mut QObject, storage)]
        #[qproperty(*mut QObject, updates)]
        #[qproperty(*mut QObject, hub)]
        #[qproperty(*mut QObject, watch)]
        #[qproperty(*mut QObject, saves)]
        #[qproperty(*mut QObject, reports)]
        #[qproperty(*mut QObject, watched)]
        #[qproperty(*mut QObject, setup)]
        #[qproperty(*mut QObject, kits)]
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
        fn copy_to_phone(self: Pin<&mut Backend>);
        #[qinvokable]
        fn open_output(self: Pin<&mut Backend>);
        #[qinvokable]
        fn update_profiles(self: Pin<&mut Backend>);
        #[qinvokable]
        fn check_tools(self: Pin<&mut Backend>);
        /// The answer to the kit-download question.
        #[qinvokable]
        fn answer_kits(self: Pin<&mut Backend>, allow: bool);
        /// Add or Not now, and Settings › App › In the app menu.
        #[qinvokable]
        fn choose_app_menu(self: Pin<&mut Backend>, on: bool);
    }

    impl cxx_qt::Threading for Backend {}
}

use crate::window::{
    BackendRust, cover_file, drain, look_again, picture_pages, session_facts, window_closed,
    window_ready,
};
