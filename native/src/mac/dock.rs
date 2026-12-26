//! Число на значке в Dock и его меню.
use gpui::{Action, App, MenuItem};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSString;

use super::Do;
use super::menu::{Line, Tray};
use crate::commands::Off;

#[derive(Default)]
pub(super) struct Dock {
    /// GPUI помнит каждое поставленное меню до конца работы: ставится только другое.
    shown: Vec<Line>,
    badge: usize,
}

impl Dock {
    pub(super) fn paint(&mut self, tray: &Tray, cx: &App) {
        let lines = tray.dock();
        if self.shown != lines {
            cx.set_dock_menu(lines.iter().map(built).collect());
            self.shown = lines;
        }
        let waiting = tray.waiting();
        if let Some(main) = MainThreadMarker::new().filter(|_| self.badge != waiting) {
            let label = (waiting > 0).then(|| NSString::from_str(&waiting.to_string()));
            NSApplication::sharedApplication(main).dockTile().setBadgeLabel(label.as_deref());
            self.badge = waiting;
        }
    }
}

fn built(line: &Line) -> MenuItem {
    let Line::Item(item) = line else { return MenuItem::separator() };
    let name = match &item.tail {
        Some(tail) => format!("{} — {tail}", item.name),
        None => item.name.clone(),
    };
    // Серой строку делает то, что её действие некому отдать.
    let action: Box<dyn Action> = match &item.deed {
        Some(deed) => Box::new(Do(deed.clone())),
        None => Box::new(Off("dock")),
    };
    MenuItem::Action { name: name.into(), action, os_action: None, checked: item.on, disabled: item.deed.is_none() }
}
