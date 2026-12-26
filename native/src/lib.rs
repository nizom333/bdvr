//! Окно bdvr на GPUI. Берёт снимок `bdvr::view` и рисует его; ядро про окно не знает.

mod access;
pub mod app;
mod bar;
pub mod commands;
pub mod create;
mod empty;
pub use bdvr_desk::feed;
pub mod find;
pub mod inspector;
mod kanban;
pub mod keys;
pub mod list;
pub mod parts;
pub mod popped;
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
mod words;
