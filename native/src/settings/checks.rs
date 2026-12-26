//! Раздел «Проверка»: скрипт проекта, его запуск по нажатию, сроки и файлы под присмотром.
use bdvr_desk::settings::{self as files, Check, Committed, Outcome, Script};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::{Control, Group, List, Row, Section, Settings, Side, View, When};
use crate::parts::{Button, Icon, named};
use crate::theme::{Theme, radius, size};

pub const SECTION: Section = Section {
    name: "Проверка",
    about: "Программа проверяет работу сама и без токенов. Скрипт берётся из общей ветки, агент его не подменит.",
    glyph: Icon::Tests,
    side: Side::Program,
    groups: &[
        Group { title: "", view: View::Check, rows: &[] },
        Group {
            title: "",
            view: View::Rows,
            rows: &[
                Row {
                    key: "checks.task_minutes",
                    title: "Срок проверки проекта",
                    hint: "Не уложилась, и задача ждёт вас",
                    why: "Этот же срок действует, когда вы откатываете влитую задачу.",
                    when: When::Resume,
                    glyph: Icon::Clock,
                    control: Control::Step { by: 5, from: 20, unit: "мин", unset: "" },
                },
                Row {
                    key: "checks.accept_minutes",
                    title: "Срок одной приёмочной проверки",
                    hint: "Проверки пишутся до кода и лежат вне репозитория",
                    why: "Не уложившаяся проверка считается непройденной.",
                    when: When::Resume,
                    glyph: Icon::Clock,
                    control: Control::Step { by: 1, from: 5, unit: "мин", unset: "" },
                },
                Row {
                    key: "queue.fixes",
                    title: "Попыток исправить",
                    hint: "Агент получает текст ошибки и чинит, потом задача ждёт вас",
                    why: "0 — после первого же провала задача ждёт вас.",
                    when: When::Resume,
                    glyph: Icon::Repeat,
                    control: Control::Step { by: 1, from: 3, unit: "", unset: "" },
                },
                Row {
                    key: "queue.accept_changes",
                    title: "Не ждать меня перед слиянием",
                    hint: "Убранный тест, правка скиллов очереди и рискованные места идут дальше сами",
                    why: "Правку настроек тестов, хуков и CI очередь всё равно покажет вам.",
                    when: When::Resume,
                    glyph: Icon::Accept,
                    control: Control::Switch,
                },
            ],
        },
        Group { title: "", view: View::Lists(&[List::Guard]), rows: &[] },
    ],
};

const RUN: &str = "Запустить сейчас";
const GOING: &str = "Идёт…";
const ABOUT: &str = "Проверка проекта. Код 0, и работу можно вливать.";
const NONE: &str = "Файла .bdvr/check в проекте нет: проверять работу программе нечем.";
const ELSEWHERE: &str = "Проверку этого проекта уже ведёт другое окно программы.";
/// Длиннее скрипт целиком не читают, а рисуется он в каждом кадре.
const LINES: usize = 300;

fn committed(how: Committed) -> &'static str {
    match how {
        Committed::Yes => "закоммичен",
        Committed::Changed => "изменён, не закоммичен",
        Committed::No => "не закоммичен",
    }
}

fn verdict(done: &Outcome) -> String {
    match done.code {
        Some(0) => "Прошла".into(),
        Some(code) => format!("Не прошла: код {code}"),
        None => format!("Не уложилась в срок: {} мин", done.minutes),
    }
}

impl Settings {
    /// Что с запущенной проверкой: она идёт вне окна.
    pub(super) fn recheck(&mut self, cx: &mut Context<Self>) {
        let now = files::checking(&self.place.project);
        if self.checking != now {
            self.checking = now;
            cx.notify();
        }
    }

    pub(super) fn script(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let card = div()
            .flex()
            .flex_col()
            .flex_none()
            .mx(px(10.))
            .mb(px(20.))
            .px(px(16.))
            .py(px(13.))
            .gap(px(8.))
            .rounded(px(radius::GROUP))
            .bg(c.tile);
        match self.files.as_ref().map(|f| &f.script) {
            None => card,
            Some(None) => card.child(said("none", Role::Label, NONE.into()).text_color(c.dim)),
            Some(Some(Err(why))) => card.child(said("why", Role::Alert, why.clone()).text_color(c.youtx)),
            Some(Some(Ok(script))) => {
                card.child(self.head(script, c)).child(text(script, c)).child(self.run(script, c, cx))
            }
        }
    }

    fn head(&self, script: &Script, c: &Theme) -> Div {
        let name = named(div().id("script"), Role::Heading, script.name.clone())
            .font_family("Menlo")
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .child(script.name.clone());
        let mark = committed(script.committed);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(14.))
            .pb(px(3.))
            .child(name)
            .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(c.dim).child(ABOUT))
            .child(said("committed", Role::Status, mark.into()).text_size(px(12.)).text_color(c.dim))
    }

    fn run(&self, script: &Script, c: &Theme, cx: &mut Context<Self>) -> Div {
        let shown = script.text.clone();
        let going = self.checking == Some(Check::Going);
        let button = Button::new("check-now", &self.shared, if going { GOING } else { RUN })
            .icon(Icon::Play)
            .small()
            .primary()
            .disabled(going)
            .on_click(cx.listener(move |this, _, _, cx| {
                files::check(&this.place.home, &this.place.project, &shown);
                this.recheck(cx);
            }));
        let (title, tail, bad) = match &self.checking {
            None | Some(Check::Going) => (None, String::new(), false),
            Some(Check::Elsewhere) => (Some(ELSEWHERE.to_owned()), String::new(), true),
            Some(Check::Done(Err(why))) => (Some(why.clone()), String::new(), true),
            Some(Check::Done(Ok(done))) => (Some(verdict(done)), done.tail.clone(), done.code != Some(0)),
        };
        let title = title.map(|title| {
            let shown = said("verdict", Role::Status, title).font_weight(FontWeight::SEMIBOLD);
            shown.when(bad, |d| d.text_color(c.youtx))
        });
        let tail = (!tail.is_empty()).then(|| {
            let lines = tail.lines().map(|line| div().min_h(px(size::SMALL_LINE)).child(line.to_owned()));
            said("tail", Role::Log, tail.clone())
                .children(lines)
                .font_family("Menlo")
                .text_size(px(size::SMALL))
                .line_height(px(size::SMALL_LINE))
                .text_color(c.dim)
        });
        div().flex().flex_col().gap(px(8.)).child(div().flex().child(button)).children(title).children(tail)
    }
}

/// Названное для чтения с экрана; что нарисовать внутри, решают снаружи.
fn said(id: &'static str, role: Role, words: String) -> gpui::Stateful<Div> {
    let shown = named(div().id(id), role, words.clone());
    match role {
        Role::Log => shown,
        _ => shown.child(words),
    }
}

/// Строки скрипта с номерами.
fn text(script: &Script, c: &Theme) -> Div {
    let total = script.text.lines().count();
    let lines = script.text.lines().take(LINES).enumerate().map(|(i, line)| {
        let number = div().flex_none().w(px(21.)).text_color(c.dim).child((i + 1).to_string());
        div().flex().child(number).child(div().flex_1().min_w_0().min_h(px(18.)).child(line.replace('\t', "    ")))
    });
    let more = (total > LINES).then(|| div().text_color(c.dim).child(format!("… ещё строк: {}", total - LINES)));
    div().flex().flex_col().font_family("Menlo").text_size(px(12.)).line_height(px(18.)).children(lines).children(more)
}
