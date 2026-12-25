// Developed by @davdxpx
//! `Library`, as 1.2's QML reads it.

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
        fn register_library(object: Pin<&mut Library>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(QString, busy)]
        #[qproperty(*mut QObject, moves)]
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
        fn stop_copy(self: Pin<&mut Library>);
        #[qinvokable]
        fn export_to(self: Pin<&mut Library>, id: QString, url: QVariant);
        #[qinvokable]
        fn show_folder(self: Pin<&mut Library>, id: QString);
        #[qinvokable]
        fn build_again(self: Pin<&mut Library>, id: QString) -> QList_QVariant;
        #[qinvokable]
        fn build_all(self: Pin<&mut Library>, ids: QList_QVariant);
        #[qinvokable]
        fn remove(self: Pin<&mut Library>, id: QString, delete_pack: bool);
    }
}

use crate::window::{LibraryRust, register_library};
