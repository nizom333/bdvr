//! Двери окна: открыть поиск и сделать выбранное в нём.
use gpui::prelude::*;
use gpui::{Context, Focusable, Window};

use super::items::{Index, Target};
use super::{Find, Memory};
use crate::app::Root;
use crate::commands::{self, Now};
use crate::parts::Place;
use crate::settings::Section;
use crate::state::Room;
use crate::tasks::By;

impl Root {
    pub(crate) fn find_anything(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_among(crate::settings::SECTIONS, window, cx);
    }

    /// То же с этими разделами настроек — для снимков.
    pub fn find_among(&mut self, sections: &'static [Section], window: &mut Window, cx: &mut Context<Self>) {
        let shared = self.shared().clone();
        if shared.popups.read(cx).is_open() {
            return;
        }
        let state = shared.state.read(cx);
        let index = Index::new(state.view(), &Now::main(self, window, cx), sections);
        let mut recent = cx.try_global::<Memory>().map(|m| m.recent.clone()).unwrap_or_default();
        // Выбранное раньше, чем открывали поиск: где человек только что был.
        recent.extend(state.visited().map(|id| Target::Task(id.to_owned()).key()));
        let root = cx.weak_entity();
        let find = cx.new(|cx| Find::new(shared.clone(), root, index, recent, cx));
        cx.default_global::<Memory>().open = Some(find.downgrade());
        let focus = find.read(cx).field.focus_handle(cx);
        shared.popups.update(cx, |popups, cx| popups.open(Place::Top, find, Some(focus), window, cx));
    }

    pub(super) fn go(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let dark = self.shared().dark;
        match target {
            Target::Task(id) => {
                window.focus(self.focus(), cx);
                self.open_task(&id, cx);
                self.change(cx, |state| state.show_inspector());
            }
            Target::Epic(id) => {
                window.focus(self.focus(), cx);
                self.open_epic(&id, cx);
            }
            Target::Command(command) => match command.place() {
                Some(place) => place(self, window, cx),
                None => commands::start(command, window, cx),
            },
            Target::Setting(key) => crate::settings::open_at(&self.shared().state, dark, key, cx),
            Target::Write(title) => {
                self.change(cx, |state| state.new_task());
                self.create().clone().update(cx, |create, cx| create.titled(&title, window, cx));
            }
        }
    }

    /// «Задачи» по эпикам, где незакрытые задачи эпика выбраны и на виду.
    fn open_epic(&mut self, id: &str, cx: &mut Context<Self>) {
        let state = self.shared().state.read(cx);
        let inside = state.view().into_iter().flat_map(|v| v.sections.iter().flat_map(|s| &s.rows));
        let inside: Vec<String> =
            inside.filter(|r| r.epic.as_ref().is_some_and(|e| e.id == id)).map(|r| r.id.clone()).collect();
        self.change(cx, |state| state.go_to(Room::Tasks));
        self.tasks().clone().update(cx, |tasks, cx| {
            tasks.arrange(By::Epic, cx);
            tasks.choose(&inside, cx);
            if let Some(first) = inside.first() {
                tasks.reveal(first, cx);
            }
        });
    }
}
