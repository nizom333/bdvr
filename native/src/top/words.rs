//! Слова шапки и пути задачи.
pub const TITLE: &str = "bdvr";

pub fn done(done: usize, all: usize) -> String {
    format!("сделано {done} из {all}")
}
