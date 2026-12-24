//! Ядро оркестратора: ведёт задачи beads одну за другой, каждую — в новой фоновой сессии
//! Claude Code. Экран (`screen`) только показывает доску и просит о действиях.
//!
//! `engine` решает, что делать дальше, и ничего не запускает. `driver` выполняет его решения
//! через `World`: настоящий мир — `bd` и `claude`, в тестах — поддельный. С человеком очередь
//! говорит через `board`.

pub mod accept;
pub mod arch;
pub mod bd;
pub mod bench;
pub mod board;
pub mod brief;
pub mod bug;
pub mod check;
pub mod claude;
pub mod clean;
pub mod clip;
pub mod config;
pub mod digest;
pub mod dock;
pub mod dolt;
mod dotdir;
pub mod driver;
pub mod ending;
pub mod engine;
pub mod environ;
pub mod finish;
pub mod flaky;
pub mod flow;
pub mod forest;
pub mod gate;
pub mod group;
pub mod guard;
pub mod handoff;
pub mod how;
pub mod import;
pub mod journal;
pub mod keys;
pub mod leftovers;
pub mod light;
pub mod list;
pub mod machine;
pub mod merge;
pub mod migrate;
pub mod model;
pub mod pace;
pub mod page;
pub mod places;
pub mod prefs;
pub mod price;
pub mod proc;
pub mod rate;
pub mod release;
pub mod remote;
pub mod report;
pub mod revert;
pub mod review;
pub mod rules;
pub mod screen;
mod scripts;
pub mod security;
pub mod sessions;
pub mod settings;
pub mod setup;
pub mod shelf;
pub mod spans;
pub mod split;
pub mod stop;
pub mod store;
pub mod study;
pub mod summary;
pub mod tab;
pub mod task;
pub mod tasks;
pub mod theme;
pub mod tidy;
pub mod words;
pub mod work;
