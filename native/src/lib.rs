//! Окно bdvr на GPUI. Берёт снимок `bdvr::view` и рисует его; ядро про окно не знает.

mod access;
pub mod app;
pub mod auto;
mod bar;
pub mod clean;
pub mod commands;
pub mod create;
pub mod digest;
mod empty;
pub mod guide;
pub use bdvr_desk::feed;
pub mod find;
pub mod first;
pub mod inspector;
mod kanban;
pub mod keys;
pub mod last;
pub mod list;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod parts;
pub mod popped;
pub mod quick;
mod read;
pub mod scheme;
pub mod session;
pub mod settings;
pub mod side;
pub mod start;
pub mod state;
pub mod tasks;
pub mod theme;
pub mod timeline;
mod top;
mod tour;
mod words;
