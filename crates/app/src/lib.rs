// Developed by @davdxpx
//! The builder's window: the QML of gui/qml with the QObjects it reads, made in Rust with cxx-qt. Each QObject has its own bridge
//! (`objects/`), with the names 1.2's Python gave it.

pub mod objects {
    pub mod backend;
    pub mod build_queue;
    pub mod entries;
    pub mod hub;
    pub mod kit_list;
    pub mod library;
    pub mod live_lines;
    pub mod log;
    pub mod moves;
    pub mod reports;
    pub mod saves;
    pub mod setup;
    pub mod storage;
    pub mod updates;
    pub mod watch;
    pub mod watched;
}
mod games;
mod hub;
mod pages;
mod prepare;
mod tasks;
pub mod window;

pub use objects::backend::qobject;
