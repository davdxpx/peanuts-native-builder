// Developed by @davdxpx
//! `Saves`, as 1.2's QML reads it.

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
        fn register_saves(object: Pin<&mut Saves>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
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
    }
}

use crate::window::{SavesRust, register_saves};
