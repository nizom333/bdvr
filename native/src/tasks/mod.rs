//! «Задачи»: все задачи проекта таблицей, по состояниям, эпикам или группам, с выбором нескольких.
mod arrange;
mod chosen;
mod errand;
mod head;
mod menu;
mod pick;
mod row;
mod table;
mod words;

use std::collections::HashSet;
use std::path::PathBuf;

use bdvr::view::{Row, View};
use gpui::prelude::*;
use gpui::{Context, Entity, FocusHandle, Focusable, Keystroke, Modifiers, Window, div, px};

pub use self::arrange::By;
use self::arrange::Line;
pub(crate) use self::errand::Doing;
use self::pick::Picked;
use crate::parts::{Input, Part, Scroll, Shared, Typed};
use crate::state::Writing;

pub struct Tasks {
    shared: Shared,
    picked: Picked,
    by: By,
    folded: HashSet<String>,
    find: Entity<Input>,
    write: Entity<Input>,
    group: Entity<Input>,
    /// Открыта строка для имени группы.
    naming: bool,
    /// Куда поставить курсор набора при следующей отрисовке.
    grab: Option<FocusHandle>,
    /// Откуда забрали курсор набора: туда он вернётся.
    back: Option<FocusHandle>,
    adding: Writing,
    /// Почему не записалась задача.
    unwritten: Option<String>,
    busy: Option<Doing>,
    /// Почему не вышло действие над выбранными.
    trouble: Option<String>,
    scroll: Scroll,
    /// Номера задач, что нарисованы в последнем кадре.
    drawn: Vec<String>,
    /// Ширина колонки справа; 0 — ей не по месту, выбранное ведёт полоса снизу.
    column: f32,
    project: Option<PathBuf>,
}

impl Tasks {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this: &mut Self, _, cx| this.follow(cx)).detach();
        let field = |name: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            let shared = shared.clone();
            cx.new(|cx| Input::new(&shared, name, cx).placeholder(hint).bare())
        };
        let find = field(words::FIND_NAME, words::FIND, cx);
        let write = field(words::WRITE_NAME, words::WRITE, cx);
        let group = field(words::GROUP_NAME, words::GROUP_NAME, cx);
        cx.subscribe(&find, |_, _, _: &Typed, cx| cx.notify()).detach();
        cx.subscribe(&write, |this: &mut Self, _, typed: &Typed, cx| {
            if *typed == Typed::Submit {
                this.add(cx);
            }
        })
        .detach();
        cx.subscribe(&group, |this: &mut Self, _, typed: &Typed, cx| {
            if *typed == Typed::Submit {
                this.put_in_group(cx);
            }
        })
        .detach();
        Self {
            shared,
            picked: Picked::default(),
            by: By::default(),
            folded: arrange::folded(),
            find,
            write,
            group,
            naming: false,
            grab: None,
            back: None,
            adding: Writing::default(),
            unwritten: None,
            busy: None,
            trouble: None,
            scroll: Scroll::default(),
            drawn: Vec::new(),
            column: 0.,
            project: None,
        }
    }

    pub fn fit(&mut self, column: f32) {
        self.column = column;
    }

    /// Выбирает задачи, как на образце макета.
    pub fn choose(&mut self, ids: &[String], cx: &mut Context<Self>) {
        self.picked = Picked::default();
        ids.iter().for_each(|id| self.picked.toggle(id));
        self.picked_anew(cx);
    }

    /// Выбранные задачи в порядке выбора — для тестов.
    pub fn chosen(&self) -> &[String] {
        &self.picked.chosen
    }

    /// Номера задач, что нарисованы, — для тестов.
    pub fn drawn(&self) -> &[String] {
        &self.drawn
    }

    /// Таблица сверху вниз: «Раздел · сколько» и номера задач — для тестов.
    pub fn shown(&self, cx: &gpui::App) -> Vec<String> {
        let Some(view) = self.shared.state.read(cx).view() else { return Vec::new() };
        let line = |line| match line {
            Line::Head { name, count, .. } => format!("{name} · {count}"),
            Line::Row(row) => row.number.clone(),
        };
        self.lines(view, cx).into_iter().map(line).collect()
    }

    fn lines<'a>(&self, view: &'a View, cx: &gpui::App) -> Vec<Line<'a>> {
        arrange::lines(arrange::parts(view, self.by), &self.folded, self.find.read(cx).text())
    }

    /// Задачи, что сейчас в таблице, сверху вниз.
    fn ids(&self, cx: &gpui::App) -> Vec<String> {
        let Some(view) = self.shared.state.read(cx).view() else { return Vec::new() };
        let id = |line| match line {
            Line::Row(row) => Some(row.id.clone()),
            Line::Head { .. } => None,
        };
        self.lines(view, cx).into_iter().filter_map(id).collect()
    }

    /// Выбранные строки в порядке выбора.
    fn rows<'a>(&self, view: &'a View) -> Vec<&'a Row> {
        let all = || view.sections.iter().flat_map(|s| &s.rows).chain(&view.done);
        self.picked.chosen.iter().filter_map(|id| all().find(|r| &r.id == id)).collect()
    }

    /// Пришёл новый снимок или выбрали другой проект.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let project = state.place().map(|p| p.project.clone());
        if project != self.project {
            self.project = project;
            (self.picked, self.folded) = (Picked::default(), arrange::folded());
            (self.busy, self.trouble, self.unwritten, self.naming) = (None, None, None, false);
            self.scroll = Scroll::default();
        } else if let Some(view) = state.view().filter(|v| !v.reading) {
            let all = || view.sections.iter().flat_map(|s| &s.rows).chain(&view.done);
            self.picked.keep(|id| all().any(|r| r.id == id));
        }
        cx.notify();
    }

    fn click(&mut self, id: &str, mods: Modifiers, cx: &mut Context<Self>) {
        if mods.secondary(cx) {
            self.picked.toggle(id);
        } else if mods.shift {
            let ids = self.ids(cx);
            self.picked.range(id, &ids);
        } else {
            self.picked = Picked::only(id);
        }
        self.picked_anew(cx);
    }

    /// Выбор сменился: прежний отказ и имя группы — не о нём.
    fn picked_anew(&mut self, cx: &mut Context<Self>) {
        (self.trouble, self.naming) = (None, false);
        cx.notify();
    }

    fn walk(&mut self, step: isize, extend: bool, cx: &mut Context<Self>) {
        let ids = self.ids(cx);
        let Some(next) = self.picked.near(step, &ids).map(str::to_owned) else { return };
        if extend {
            self.picked.range(&next, &ids);
        } else {
            self.picked = Picked::only(&next);
        }
        self.reveal(&next, cx);
        self.picked_anew(cx);
    }

    fn fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.folded.remove(key) {
            self.folded.insert(key.to_owned());
        }
        cx.notify();
    }

    fn arrange(&mut self, by: By, cx: &mut Context<Self>) {
        self.by = by;
        self.scroll = Scroll::default();
        cx.notify();
    }

    /// Ставит курсор набора в поиск.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.grab = Some(self.find.focus_handle(cx));
        cx.notify();
    }

    /// `Esc` в поле: набранное стирается, клавиши снова у окна.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.update(cx, |find, cx| find.set_text("", cx));
        self.naming = false;
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }
}

impl Part for Tasks {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let mods = key.modifiers;
        match key.key.as_str() {
            "up" if !mods.alt => self.walk(-1, mods.shift, cx),
            "down" if !mods.alt => self.walk(1, mods.shift, cx),
            "a" if mods.secondary(cx) => {
                let ids = self.ids(cx);
                self.picked.all(&ids);
                self.picked_anew(cx);
            }
            "f" if mods.secondary(cx) => self.search(cx),
            "escape" => {
                self.find.update(cx, |find, cx| find.set_text("", cx));
                self.picked.collapse();
                self.picked_anew(cx);
            }
            _ => {}
        }
    }
}

impl Render for Tasks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(field) = self.grab.take() {
            self.back = window.focused(cx).filter(|f| *f != field).or(self.back.take());
            window.focus(&field, cx);
        }
        let c = self.shared.theme(window);
        let many = self.picked.chosen.len() > 1;
        let column = (many && self.column > 0.).then(|| self.column_panel(c, cx));
        let bar = (many && self.column == 0.).then(|| self.bar(c, cx));
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.header(c, cx))
            .child(self.names(c, window))
            .child(self.write_row(c, cx))
            .child(self.table(c, window, cx))
            .children(bar);
        div().size_full().flex().child(main).children(column.map(|column| column.w(px(self.column))))
    }
}
