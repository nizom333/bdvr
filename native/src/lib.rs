//! Окно bdvr на GPUI. Берёт снимок `bdvr::view` и рисует его; ядро про окно не знает.

pub mod app;
mod bar;
pub use bdvr_desk::feed;
pub mod inspector;
mod kanban;
pub mod list;
pub mod parts;
pub mod scheme;
pub mod side;
pub mod state;
pub mod theme;
pub mod timeline;
mod top;
mod words;
