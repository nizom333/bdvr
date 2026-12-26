//! Само окно: заголовок с выбором проектов, разделы слева, строки и пояснение внизу.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use bdvr_desk::settings::{Check, Facts, Files, List};
use gpui::prelude::*;
use gpui::{Bounds, Context, Div, Entity, FocusHandle, FontWeight, Pixels, Subscription, Task, Window, div, px};

use super::edit::{Hope, Said};
use super::lists::Adding;
use super::rows::Drawn;
use super::turn::Turn;
use super::typing::Field;
use super::{Row, Section, words};
use crate::parts::{Input, Scroll, Segmented, Shared, Typed};
use crate::state::{Place, State};
use crate::theme::{Theme, size};

/// Слева в заголовке кнопки системы; на Windows их там нет.
const LIGHTS: f32 = if cfg!(target_os = "macos") { 81. } else { 16. };

pub struct Settings {
    pub(super) shared: Shared,
    pub(super) focus: FocusHandle,
    pub(super) sections: &'static [Section],
    /// Открытый раздел.
    pub(super) at: usize,
    turn: Turn,
    /// Смотрят и пишут для одного проекта, а не для всех.
    pub(super) project: bool,
    pub(super) place: Place,
    /// `None` — ещё читаются.
    pub(super) files: Option<Files>,
    /// Что знает доска проекта: замер и обычная цена задач.
    pub(super) facts: Facts,
    /// Почему замер не вышел.
    pub(super) measure_said: Option<String>,
    /// Поля «дописать» у списков проекта.
    pub(super) adding: [Option<Adding>; 3],
    pub(super) list_said: Option<(List, String)>,
    pub(super) money: super::usage::Money,
    /// Что с проверкой проекта, запущенной из окна.
    pub(super) checking: Option<Check>,
    pub(super) hopes: Vec<Hope>,
    pub(super) turn_of_write: u64,
    pub(super) writing: Option<Task<()>>,
    pub(super) said: Option<(&'static str, Said)>,
    /// Строка, о которой говорят внизу; пока не выбрали — первая.
    pub(super) picked: Option<&'static str>,
    pub(super) search: Entity<Input>,
    pub(super) fields: HashMap<&'static str, Field>,
    /// Поля пора сверить с файлами.
    pub(super) refill: bool,
    /// У этой строки вместо списка набирают своё имя.
    pub(super) naming: Option<&'static str>,
    pub(super) scroll: Scroll,
    pub(super) rail_scroll: Scroll,
    pub(super) drawn: Drawn,
    /// К этой строке прокрутить, как только она нарисуется.
    pub(super) wanted: Rc<Cell<Option<&'static str>>>,
    pub(super) selects: RefCell<HashMap<&'static str, Rc<Cell<Bounds<Pixels>>>>>,
    pub(super) _from: Subscription,
    _reading: Task<()>,
}

impl Settings {
    pub(super) fn new(
        from: &Entity<State>,
        dark: Option<bool>,
        sections: &'static [Section],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let place = from.read(cx).place().cloned().expect("окно открывают только из проекта");
        let shared = Shared::new(State::new(None, Some(place.clone()), None), dark, cx);
        let search = cx.new(|cx| Input::new(&shared, words::FIND_NAME, cx).placeholder(words::FIND).bare());
        cx.subscribe(&search, |this: &mut Self, _, event: &Typed, cx| match event {
            Typed::Changed => {
                (this.picked, this.said) = (None, None);
                this.scroll.handle.set_offset(Default::default());
                cx.notify();
            }
            Typed::Submit => this.open_found(cx),
        })
        .detach();
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.shared.keys_to(&this.focus, cx), cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.reread(cx);
                this.reread_facts(cx);
            }
            cx.notify();
        })
        .detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| this.commit_all(cx));
            true
        });
        // Записать начатое надо и после того, как окно закрыли.
        cx.on_release(|this, _| {
            if let Some(writing) = this.writing.take() {
                writing.detach();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            _from: cx.observe(from, |_, _, _| {}),
            _reading: Self::watch(cx),
            shared,
            focus,
            sections,
            at: 0,
            turn: Turn::new(0),
            project: false,
            place,
            files: None,
            facts: Facts::default(),
            measure_said: None,
            adding: [None, None, None],
            checking: None,
            list_said: None,
            money: Default::default(),
            hopes: Vec::new(),
            turn_of_write: 0,
            writing: None,
            said: None,
            picked: None,
            search,
            fields: HashMap::new(),
            refill: false,
            naming: None,
            scroll: Scroll::default(),
            rail_scroll: Scroll::default(),
            drawn: Rc::default(),
            wanted: Rc::default(),
            selects: RefCell::default(),
        }
        .followed(from, cx)
    }

    fn followed(mut self, from: &Entity<State>, cx: &mut Context<Self>) -> Self {
        self.follow(from, cx);
        self.reread_facts(cx);
        self
    }

    /// Открывает раздел с этой строкой выбранной и с этими данными доски — для снимков и тестов.
    pub fn show(&mut self, name: &str, key: &str, facts: Facts, cx: &mut Context<Self>) {
        let Some(at) = self.sections.iter().position(|s| s.name == name) else { return };
        let mut rows = self.sections[at].groups.iter().flat_map(|g| g.rows);
        let picked = rows.find(|r| r.key == key).map(|r| r.key);
        self.facts = facts;
        (self.at, self.picked) = (at, picked);
        cx.notify();
    }

    pub(super) fn asked<'a>(&self, cx: &'a gpui::App) -> &'a str {
        self.search.read(cx).text().trim()
    }

    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.set_text("", cx));
        self.scroll.handle.set_offset(Default::default());
        cx.notify();
    }

    pub(super) fn pick(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.picked = Some(key);
        cx.notify();
    }

    /// Открывает раздел, а с `row` — на этой строке.
    pub(super) fn go(&mut self, at: usize, row: Option<&'static str>, cx: &mut Context<Self>) {
        self.clear_search(cx);
        (self.at, self.picked, self.said, self.naming) = (at, row, None, None);
        self.wanted.set(row);
        self.reread_usage(cx);
        cx.notify();
    }

    fn open_found(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let chosen = rows.iter().find(|(_, r)| self.picked == Some(r.key)).or(rows.first());
        if let Some(&(at, row)) = chosen.filter(|_| !self.asked(cx).is_empty()) {
            self.go(at, Some(row.key), cx);
        }
    }

    pub(super) fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let now = rows.iter().position(|(_, r)| self.picked == Some(r.key));
        let next = now.map_or(0, |at| at.saturating_add_signed(by).min(rows.len().saturating_sub(1)));
        if let Some((_, row)) = rows.get(next) {
            self.wanted.set(Some(row.key));
            self.pick(row.key, cx);
        }
    }

    /// О какой строке говорят внизу.
    pub(super) fn told_about(&self, cx: &gpui::App) -> Option<&'static Row> {
        let rows = self.rows(cx);
        rows.iter().find(|(_, r)| self.picked == Some(r.key)).or(rows.first()).map(|(_, r)| *r)
    }

    fn header(&self, title: String, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let scope = Segmented::new("scope", &self.shared, usize::from(self.project))
            .choice(words::EVERYWHERE, None)
            .choice(words::only(&self.project_name()), None)
            .on_pick(move |i, _, cx| {
                this.update(cx, |this, cx| {
                    (this.project, this.said, this.naming, this.refill) = (i == 1, None, None, true);
                    cx.notify();
                });
            });
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(44.))
            .pl(px(LIGHTS))
            .pr(px(10.))
            .gap(px(12.))
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(scope)
    }

    fn body(&mut self, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let still = self.shared.motion.still(window, cx);
        let shown = self.turn.frame(self.at, still, window, cx);
        let searching = !self.asked(cx).is_empty();
        let about = match searching {
            true if self.rows(cx).is_empty() => words::NOT_FOUND,
            true => words::FOUND_ABOUT,
            false => self.sections[shown.at].about,
        };
        let rows = match searching {
            true => self.found_rows(c, window, cx),
            false => self.section_rows(shown.at, c, window, cx),
        };
        let skipped = self.files.as_ref().and_then(|f| f.skipped.first()).map(|what| words::skipped(what));
        let foot = self.told_about(cx).and_then(|row| self.foot(row, c));
        let list = div()
            .relative()
            .flex_1()
            .min_h_0()
            .opacity(if searching { 1. } else { shown.opacity })
            .top(px(if searching { 0. } else { shown.drop }))
            .child(self.scroll.area("rows", c, rows));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(div().flex_none().px(px(10.)).pt(px(3.)).text_color(c.dim).child(about))
            .children(skipped.map(|words| div().flex_none().px(px(10.)).pt(px(4.)).text_color(c.youtx).child(words)))
            .child(div().flex_none().h(px(19.)))
            .child(list)
            .children(foot)
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refill(window, cx);
        crate::commands::watch(window, cx);
        let c = self.shared.theme(window);
        let title = match self.asked(cx) {
            "" => self.sections[self.at].name.to_owned(),
            _ => words::found(self.rows(cx).len()),
        };
        let (header, rail) = (self.header(title, cx), self.rail(&c, cx));
        let body = self.body(&c, window, cx);
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(c.win)
            .text_color(c.ink)
            .text_size(px(size::FONT))
            .line_height(px(size::LINE))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e, window, cx| this.key(e, window, cx)))
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
            }))
            .child(header)
            .child(div().flex().flex_1().min_h_0().gap(px(12.)).px(px(10.)).pb(px(10.)).child(rail).child(body))
            .child(self.shared.popups.clone())
            .child(self.shared.tip.clone())
    }
}
