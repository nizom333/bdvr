//! Раздел «Уборка»: сколько что хранить и что очередь делает раз в несколько эпиков.
use bdvr_desk::settings::{self as files, Schedule};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::step::Press;
use super::{Control, Group, Row, Section, Settings, Side, View, When, words};
use crate::parts::{Icon, named};
use crate::theme::Theme;

const fn days(key: &'static str, title: &'static str, hint: &'static str, why: &'static str, glyph: Icon) -> Row {
    let control = Control::Step { by: 5, from: 30, unit: "дней", unset: "" };
    Row { key, title, hint, why, when: When::Clean, glyph, control }
}

const fn copies(key: &'static str, title: &'static str, hint: &'static str, from: u32) -> Row {
    let why = "Только у своего хранилища задач. Проект может это только увеличить.";
    let control = Control::Step { by: 1, from, unit: "", unset: "" };
    Row { key, title, hint, why, when: When::Now, glyph: Icon::Save, control }
}

pub const SECTION: Section = Section {
    name: "Уборка",
    about: "Что убирать самой программе и когда искать плохие места в коде.",
    glyph: Icon::Clean,
    side: Side::Around,
    groups: &[
        Group {
            title: "",
            view: View::Rows,
            rows: &[
                days(
                    "queue.log_days",
                    "Хранить журналы очереди",
                    "Старше убирает «Уборка»",
                    "Переписку законченных задач она не трогает.",
                    Icon::Recent,
                ),
                days(
                    "found.keep_days",
                    "Хранить снимки задач",
                    "Считая от закрытия задачи",
                    "Снимки из находок, которые ещё ждут разбора, остаются.",
                    Icon::Image,
                ),
                copies("tasks.backup_days", "Дневных копий задач", "По одной в день", 14),
                copies("tasks.backup_months", "Месячных копий задач", "По одной в месяц", 6),
            ],
        },
        Group {
            title: "По расписанию",
            view: View::Schedule,
            rows: &[Row {
                key: "retro.every",
                title: "Разбирать ошибки",
                hint: "Сессия смотрит, где было трудно, и предлагает, что поправить в проверках и правилах",
                why: "Это платная сессия: она идёт после закрытого эпика, по последним эпикам.",
                when: When::Now,
                glyph: Icon::Repeat,
                control: Control::Every,
            }],
        },
    ],
};

/// Название, пояснение и место расписания в `Facts::every`.
const SCHEDULED: [(Schedule, &str, &str); 2] = [
    (
        Schedule::Tidy,
        "Искать плохие места в коде",
        "Скрипт находит длинные функции, повторы и пропущенные тесты, одна сессия sonnet выбирает до пяти и \
         заводит отложенные задачи. До $3 за раз.",
    ),
    (
        Schedule::Arch,
        "Напоминать о проверке архитектуры",
        "Очередь напишет строку в ленту. Сама проверка не запускается никогда.",
    ),
];

impl Settings {
    fn set_schedule(&mut self, at: usize, every: u32, cx: &mut Context<Self>) {
        let Some(all) = &mut self.facts.every else { return };
        all[at] = every;
        (self.said, self.schedule_said) = (None, None);
        cx.notify();
        let (place, what) = (self.place.clone(), SCHEDULED[at].0);
        let before = self.writing.take();
        self.writing = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let at = place.clone();
            let done = cx.background_spawn(async move { files::schedule(&at.home, &at.project, what, every) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.place == place
                    && let Err(why) = done
                {
                    this.schedule_said = Some(why);
                    this.reread_facts(cx);
                    cx.notify();
                }
            });
        }));
    }

    /// Расписания проекта из его доски, а под ними — настройки того же рода.
    pub(super) fn schedules(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let shown = self.facts.every.into_iter().flat_map(|all| all.into_iter().enumerate());
        let lines = shown.map(|(at, every)| {
            let (_, title, hint) = SCHEDULED[at];
            let press = |next: u32| -> Press {
                Some(std::rc::Rc::new(move |this: &mut Self, cx: &mut Context<Self>| this.set_schedule(at, next, cx)))
            };
            let down = (every > 0).then(|| press(every - 1)).flatten();
            let value = div().flex_1().text_center().child(words::every(every));
            let stepper = self.stepper(title, title, value, down, press(every.saturating_add(1)), c, cx);
            let text = div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_size(px(12.)).text_color(c.dim).child(hint));
            named(div().id(title), Role::ListItem, format!("{title}, {}", words::every(every)))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .min_h(px(52.))
                .px(px(10.))
                .py(px(8.))
                .when(at > 0, |d| d.child(div().absolute().top_0().left(px(10.)).right(px(10.)).h(px(1.)).bg(c.line)))
                .child(text)
                .child(stepper)
        });
        let why = self.schedule_said.clone().map(|why| {
            let shown = named(div().id("schedule-said"), Role::Alert, why.clone()).child(why);
            shown.px(px(10.)).text_size(px(12.)).text_color(c.youtx)
        });
        div().flex().flex_col().flex_none().children(lines).children(why)
    }
}
