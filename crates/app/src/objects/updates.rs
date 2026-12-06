// Developed by @davdxpx
//! `Updates`, as 1.2's QML reads it.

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
        fn register_updates(object: Pin<&mut Updates>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(QString, state)]
        #[qproperty(QMap_QString_QVariant, release)]
        #[qproperty(QString, message)]
        #[qproperty(bool, on_start, READ, NOTIFY)]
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
    }
}

use crate::window::{UpdatesRust, register_updates};
