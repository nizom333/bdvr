//! Ядро оркестратора: ведёт задачи beads одну за другой, каждую — в новой фоновой сессии
//! Claude Code. Экрана здесь нет: окно и команды — клиенты этого ядра.
//!
//! `engine` решает, что делать дальше, и ничего не запускает. `driver` выполняет его решения
//! через `World`: настоящий мир — `bd` и `claude`, в тестах — поддельный.

pub mod bd;
pub mod claude;
pub mod driver;
pub mod engine;
pub mod forest;
pub mod light;
pub mod machine;
pub mod model;
pub mod proc;
pub mod rules;
pub mod store;
