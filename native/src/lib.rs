//! Окно bdvr на GPUI. Берёт снимок `bdvr::view` и рисует его; ядро про окно не знает.

pub mod app;
mod digits;
mod draw;
#[path = "../../window/src/feed.rs"]
#[allow(dead_code)]
pub mod feed;
mod scheme;
mod stage;
mod theme;
mod timeline;
mod words;
