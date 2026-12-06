// Developed by @davdxpx
//! `Setup`, as 1.2's QML reads it.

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
        fn register_setup(object: Pin<&mut Setup>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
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
}

use crate::window::{SetupRust, register_setup};
