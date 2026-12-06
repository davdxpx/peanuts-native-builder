// Developed by @davdxpx
//! `BuildQueue`, as 1.2's QML reads it.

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
        fn register_build_queue(object: Pin<&mut BuildQueue>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(*mut QObject, model)]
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
    }
}

use crate::window::{BuildQueueRust, register_build_queue};
