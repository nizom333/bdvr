//! «Задачи»: все задачи проекта таблицей или досками, по состояниям, эпикам или группам, с выбором нескольких.
mod alike;
mod arrange;
mod board;
mod card;
mod chosen;
mod columns;
mod errand;
mod fixes;
mod head;
mod keys;
mod menu;
mod moving;
mod panel;
mod pick;
mod row;
mod screen;
mod table;
mod words;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use bdvr::view::{Row, View};
use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, FocusHandle, Focusable, Modifiers, Pixels, ScrollHandle, Window};

pub use self::arrange::By;
use self::arrange::Line;
pub(crate) use self::errand::Doing;
use self::fixes::Fixing;
use self::pick::Picked;
use crate::parts::drag::Drag;
use crate::parts::slot::Memory;
use crate::parts::{Input, Scroll, Shared, Typed};
use crate::state::Writing;

type Edges = Rc<RefCell<Vec<(String, Bounds<Pixels>)>>>;

pub struct Tasks {
    shared: Shared,
    picked: Picked,
    by: By,
    folded: HashSet<String>,
    find: Entity<Input>,
    write: Entity<Input>,
    group: Entity<Input>,
    /// Открыта строка для имени группы: что с ней сделать.
    naming: Option<Doing>,
    /// Куда поставить курсор набора при следующей отрисовке.
    grab: Option<FocusHandle>,
    /// Откуда забрали курсор набора: туда он вернётся.
    back: Option<FocusHandle>,
    adding: Writing,
    similar: alike::Similar,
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
    /// Досками, а не таблицей.
    boards: bool,
    /// Колонка, по которой ходят.
    at: String,
    /// Узкие колонки, что раскрыли щелчком.
    unfolded: HashSet<String>,
    lists: HashMap<String, Scroll>,
    across: ScrollHandle,
    /// Где колонки в последнем кадре: по ним находят, куда отпустили карточку.
    edges: Edges,
    memory: Memory,
    drag: Option<Drag>,
    /// Откуда и какую задачу тащат.
    carried: (String, String),
    /// Щелчок после перетаскивания — не выбор карточки.
    dragged: bool,
    /// Открыта строка «+ Задача» на досках.
    writing: bool,
    /// Нажали `Enter`: меню открывают в ближайшем кадре, там есть окно.
    menu_asked: bool,
    fixing: Fixing,
    fixes_scroll: Scroll,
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
            match typed {
                Typed::Submit => this.add(cx),
                Typed::Changed => this.look_alike(false, cx),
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
            naming: None,
            grab: None,
            back: None,
            adding: Writing::default(),
            unwritten: None,
            similar: Default::default(),
            busy: None,
            trouble: None,
            scroll: Scroll::default(),
            drawn: Vec::new(),
            column: 0.,
            project: None,
            boards: false,
            at: String::new(),
            unfolded: HashSet::new(),
            lists: HashMap::new(),
            across: ScrollHandle::new(),
            edges: Rc::default(),
            memory: Memory::default(),
            drag: None,
            carried: Default::default(),
            dragged: false,
            writing: false,
            menu_asked: false,
            fixing: Fixing::default(),
            fixes_scroll: Scroll::default(),
        }
    }

    /// Курсор в строке набора досок: она пропадает вместе с колонками, пока их читают.
    pub(crate) fn waits(&self, focused: &FocusHandle, cx: &gpui::App) -> bool {
        self.boards && *focused == self.write.focus_handle(cx)
    }

    pub fn fit(&mut self, column: f32) {
        self.column = column;
    }

    /// Раскладывает таблицей или досками.
    pub fn lay(&mut self, boards: bool, cx: &mut Context<Self>) {
        self.boards = boards;
        self.drag = None;
        (self.trouble, self.writing) = (None, false);
        cx.notify();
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
        if self.boards {
            return self.board_ids(view, cx);
        }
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
            (self.busy, self.trouble, self.unwritten, self.naming) = (None, None, None, None);
            self.scroll = Scroll::default();
            (self.unfolded, self.lists, self.drag, self.writing) = Default::default();
            self.fixing.anew();
            self.similar = Default::default();
        } else if let Some(view) = state.view().filter(|v| !v.reading) {
            let all = || view.sections.iter().flat_map(|s| &s.rows).chain(&view.done);
            self.picked.keep(|id| all().any(|r| r.id == id));
        }
        self.check(cx);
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
        (self.trouble, self.naming) = (None, None);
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
        self.naming = None;
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }
}
