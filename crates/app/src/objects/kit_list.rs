// Developed by @davdxpx
//! `KitList` (`backend.kits`): Settings › Kits, which 1.2 did not have (KitSettings.qml).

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
        fn register_kit_list(object: Pin<&mut KitList>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(bool, allowed)]
        #[qproperty(bool, asked)]
        #[qproperty(QString, packer)]
        #[qproperty(bool, update_needed)]
        #[qproperty(QString, refused)]
        #[qproperty(QString, feed_status)]
        #[qproperty(QString, trust_status)]
        #[qproperty(QList_QVariant, list)]
        #[qproperty(QString, size)]
        /// What is fetched now (games.rs, Jobs::show).
        #[qproperty(QMap_QString_QVariant, work)]
        #[qproperty(bool, packer_missing)]
        type KitList = super::KitListRust;

        #[qsignal]
        fn changed(self: Pin<&mut KitList>);
        #[qinvokable]
        fn allow(self: Pin<&mut KitList>, on: bool);
        #[qinvokable]
        fn remove(self: Pin<&mut KitList>, title_id: QString);
        #[qinvokable]
        fn import_kits(self: Pin<&mut KitList>, urls: QList_QVariant);
        #[qinvokable]
        fn get(self: Pin<&mut KitList>, title_id: QString);
        #[qinvokable]
        fn update_all(self: Pin<&mut KitList>);
        #[qinvokable]
        fn use_version(self: Pin<&mut KitList>, title_id: QString, sha: QString, later: bool);
        #[qinvokable]
        fn packer_now(self: Pin<&mut KitList>);
        #[qinvokable]
        fn stop(self: Pin<&mut KitList>, title_id: QString);
        #[qinvokable]
        fn retry(self: Pin<&mut KitList>, again: bool);
    }
}

use crate::window::{KitListRust, register_kit_list};
