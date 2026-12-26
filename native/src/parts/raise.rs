//! Вывести окно вперёд так, чтобы его увидели и из чужой программы.
use std::rc::Rc;

use gpui::{App, Global, Window};

struct Front(Rc<dyn Fn(&mut App)>);

impl Global for Front {}

/// Чем выводить вперёд саму программу вместо системы: тесты смотрят, просили ли об этом.
pub fn front_by(front: impl Fn(&mut App) + 'static, cx: &mut App) {
    cx.set_global(Front(Rc::new(front)));
}

/// Выводит окно вперёд вместе с программой: одно окно на Mac остаётся позади чужой.
pub fn raise(window: &mut Window, cx: &mut App) {
    // Само окно — только здесь; программу выводит следующая строка.
    #[expect(clippy::disallowed_methods)]
    window.activate_window();
    match cx.try_global::<Front>().map(|f| f.0.clone()) {
        Some(front) => front(cx),
        None => cx.activate(true),
    }
}
