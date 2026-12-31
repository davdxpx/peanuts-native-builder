// Developed by @davdxpx
//! `Reports`, as 1.2's QML reads it.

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

    extern "Rust" {
        /// The object was made: the Rust side keeps where it is.
        fn register_reports(object: Pin<&mut Reports>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(QMap_QString_QVariant, stops)]
        #[qproperty(QMap_QString_QVariant, report)]
        /// {serial: the sessions played on it, newest first} (devices::sessions).
        #[qproperty(QMap_QString_QVariant, sessions)]
        #[qproperty(*mut QObject, live)]
        #[qproperty(QMap_QString_QVariant, live_state)]
        #[qproperty(QString, watching)]
        #[qproperty(QString, making)]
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
        /// Report how it runs: the test report of `<serial>/<session>` with the answer's status.
        #[qinvokable]
        fn test_report(self: Pin<&mut Reports>, key: QString, status: QString) -> QString;
        #[qinvokable]
        fn open_form(self: Pin<&mut Reports>, name: QString, text: QString);
        #[qinvokable]
        fn open_logs(self: Pin<&mut Reports>, serial: QString);
        /// The session card: saved as a picture, or copied for "".
        #[qinvokable]
        fn put_card(self: Pin<&mut Reports>, key: QString, device: bool, url: QVariant);
        #[qinvokable]
        fn save_live(self: Pin<&mut Reports>, url: QVariant);
    }
}

use crate::window::{ReportsRust, register_reports};
