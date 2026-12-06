// Developed by @davdxpx
//! `Storage`, as 1.2's QML reads it.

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
        fn register_storage(object: Pin<&mut Storage>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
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
    }
}

use crate::window::{StorageRust, register_storage};
