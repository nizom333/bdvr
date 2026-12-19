//! Ядро оркестратора: ведёт задачи beads одну за другой, каждую — в новой фоновой сессии
//! Claude Code. Экран (`screen`) только показывает доску и просит о действиях.
//!
//! `engine` решает, что делать дальше, и ничего не запускает. `driver` выполняет его решения
//! через `World`: настоящий мир — `bd` и `claude`, в тестах — поддельный. С человеком очередь
//! говорит через `board`.

pub mod bd;
pub mod board;
pub mod claude;
pub mod driver;
pub mod engine;
pub mod forest;
pub mod journal;
pub mod light;
pub mod machine;
pub mod model;
pub mod pace;
pub mod price;
pub mod proc;
pub mod rate;
pub mod rules;
pub mod screen;
pub mod setup;
pub mod words;
