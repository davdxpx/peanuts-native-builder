// Developed by @davdxpx
//! `Watched`, as 1.2's QML reads it.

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
        fn register_watched(object: Pin<&mut Watched>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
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
    }
}

use crate::window::{WatchedRust, register_watched};
