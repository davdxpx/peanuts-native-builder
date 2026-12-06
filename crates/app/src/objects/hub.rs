// Developed by @davdxpx
//! `Hub`, as 1.2's QML reads it.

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
        fn register_hub(object: Pin<&mut Hub>);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qproperty(QList_QVariant, cards)]
        #[qproperty(QMap_QString_QVariant, panel)]
        #[qproperty(QString, busy)]
        type Hub = super::HubRust;

        #[qsignal]
        fn arrived(self: Pin<&mut Hub>);
        #[qsignal]
        fn device_ready(self: Pin<&mut Hub>, serial: QString, transport: QString, name: QString);
        #[qsignal]
        fn found(self: Pin<&mut Hub>, serial: QString);
        #[qsignal]
        fn settled(self: Pin<&mut Hub>, serial: QString, transport: QString, name: QString);
        #[qsignal]
        fn paired(self: Pin<&mut Hub>, ok: bool);
        #[qinvokable]
        fn set_findings(self: Pin<&mut Hub>, serial: QString, findings: QMap_QString_QVariant);
        #[qinvokable]
        fn close_panel(self: Pin<&mut Hub>);
        #[qinvokable]
        fn rename(self: Pin<&mut Hub>, serial: QString, name: QString);
        #[qinvokable]
        fn forget(self: Pin<&mut Hub>, serial: QString);
        #[qinvokable]
        fn choose_app(self: Pin<&mut Hub>, serial: QString, package: QString);
        #[qinvokable]
        fn open_app(self: Pin<&mut Hub>, serial: QString);
        #[qinvokable]
        fn pair(self: Pin<&mut Hub>, address: QString, code: QString);
    }
}

use crate::window::{HubRust, register_hub};
