//! Окно bdvr на GPUI. Берёт снимок `bdvr::view` и рисует его; ядро про окно не знает.

pub mod app;
#[path = "../../window/src/feed.rs"]
#[allow(dead_code)]
pub mod feed;
mod inspector;
mod kanban;
mod list;
pub mod parts;
mod scheme;
mod side;
pub mod state;
pub mod theme;
mod timeline;
mod top;
mod words;
