//! Раздел «Расходы»: черта недели, потолки задачи, запуска и суток и темп.
use bdvr::settings;
use bdvr_desk::usage::{Spent, Task};
use gpui::prelude::*;
use gpui::{Div, Role, div, px};

use super::usage::Age;
use super::{Control, Group, Row, Section, Settings, Side, View, When};
use crate::parts::{Icon, named};
use crate::theme::{Theme, size};

pub const SECTION: Section = Section {
    name: "Расходы",
    about: "Где очередь остановится. Дойдя до черты, она доводит начатое и ждёт вас.",
    glyph: Icon::Money,
    side: Side::Around,
    groups: &[
        Group {
            title: "",
            view: View::Week,
            rows: &[Row {
                key: "queue.week_limit",
                title: "Остановка по неделе",
                hint: "На этой доле недельного лимита новые задачи не берутся",
                why: "Окно «5 часов» держит очередь только на 99%. Если лимиты прочитать не удалось, черта не \
                      действует. Проект может предел только понизить.",
                when: When::Resume,
                glyph: Icon::Money,
                control: Control::Step { by: 1, from: 85, unit: "%", unset: "" },
            }],
        },
        Group {
            title: "Потолки и пределы",
            view: View::Rows,
            rows: &[
                Row {
                    key: "queue.cap_tokens",
                    title: "Задача",
                    hint: "Все её сессии вместе",
                    why: "Дошедшая до потолка задача ждёт вас.",
                    when: When::Run,
                    glyph: Icon::Money,
                    control: Control::Step { by: 1, from: 20, unit: "млн токенов", unset: "" },
                },
                Row {
                    key: "queue.cap",
                    title: "Задача в долларах",
                    hint: "По прайсу API",
                    why: "Считается по ценам API, даже когда вы платите подпиской.",
                    when: When::Run,
                    glyph: Icon::Money,
                    control: Control::Step { by: 5, from: 40, unit: "$", unset: "" },
                },
                Row {
                    key: "queue.cap_tokens_bug",
                    title: "Баг",
                    hint: "Действует меньший из двух потолков",
                    why: "Баг чинится короткой сессией: долгая значит, что она сбилась.",
                    when: When::Run,
                    glyph: Icon::Money,
                    control: Control::Step { by: 1, from: 3, unit: "млн токенов", unset: "" },
                },
                Row {
                    key: "queue.budget",
                    title: "Один запуск очереди",
                    hint: "Начатое доводится, новых задач не будет",
                    why: "Счёт идёт с начала запуска и переживает остановку.",
                    when: When::Run,
                    glyph: Icon::Money,
                    control: Control::Step { by: 5, from: 20, unit: "$", unset: "без предела" },
                },
                Row {
                    key: "queue.day_budget",
                    title: "Сутки",
                    hint: "По всем запускам проекта",
                    why: "Сутки начинаются в полночь по часам компьютера.",
                    when: When::Run,
                    glyph: Icon::Money,
                    control: Control::Step { by: 10, from: 100, unit: "$", unset: "без предела" },
                },
            ],
        },
        Group {
            title: "",
            view: View::Rows,
            rows: &[Row {
                key: "queue.pace",
                title: "Тратить неделю равномерно",
                hint: "Новая задача ждёт, пока лимит уходит быстрее времени",
                why: "К середине недели тратится не больше половины лимита с запасом в 10%.",
                when: When::Run,
                glyph: Icon::Clock,
                control: Control::Switch,
            }],
        },
    ],
};

const NO_TASKS: &str = "Задач в работе нет";
const NO_BUGS: &str = "Багов в работе нет";
const NO_RUNS: &str = "Запусков ещё не было";
const NO_SPENT: &str = "Расход не прочитался";

/// «4,2», «21».
fn amount(value: f64) -> String {
    let tenths = (value * 10.).round() / 10.;
    if tenths >= 10. || tenths.fract() == 0. {
        format!("{tenths:.0}")
    } else {
        format!("{tenths:.1}").replace('.', ",")
    }
}

/// Что сказать о расходе у потолка и какая доля потолка занята.
fn spent_at(key: &str, spent: &Spent, cap: Option<u32>, bug_cap: Option<u32>) -> Option<(String, Option<f32>)> {
    let part = |used: u64, cap: Option<u32>| cap.map(|cap| used as f32 / (cap as f32 * 1e6));
    let millions = |n: u64| amount(n as f64 / 1e6);
    let task = |t: &Task, said: String| format!("Задача {}: уже {said}", t.number);
    let none = |words: &str| (words.to_owned(), None);
    Some(match key {
        "queue.cap_tokens" => spent
            .task
            .as_ref()
            .map_or_else(|| none(NO_TASKS), |t| (task(t, format!("{} млн", millions(t.tokens))), part(t.tokens, cap))),
        "queue.cap" => spent
            .task
            .as_ref()
            .map_or_else(|| none(NO_TASKS), |t| (task(t, format!("${}", millions(t.micros))), part(t.micros, cap))),
        "queue.cap_tokens_bug" => spent.bug.as_ref().map_or_else(
            || none(NO_BUGS),
            |t| (task(t, format!("{} млн", millions(t.tokens))), part(t.tokens, cap.min(bug_cap).or(cap))),
        ),
        "queue.budget" => {
            spent.run.map_or_else(|| none(NO_RUNS), |run| (format!("Этот запуск: ${}", millions(run)), part(run, cap)))
        }
        "queue.day_budget" => (format!("Сегодня: ${}", millions(spent.day)), part(spent.day, cap)),
        _ => return None,
    })
}

impl Settings {
    fn acting(&self, key: &str) -> Option<u32> {
        let entry = settings::find(key).ok()?;
        settings::resolve(entry, &self.files.as_ref()?.layers).0.int()
    }

    /// Расход рядом с потолком; у остальных строк его нет.
    pub(super) fn meter(&self, key: &str, c: &Theme) -> Option<Div> {
        let usage = self.money.usage.as_ref();
        let spent = usage.and_then(|u| u.spent.as_ref());
        let cap = self.acting(key);
        // Потолок бага не выше общего.
        let cap = if key == "queue.cap_tokens_bug" { self.acting("queue.cap_tokens") } else { cap };
        let (said, part) = spent_at(key, &spent.cloned().unwrap_or_default(), cap, self.acting(key))?;
        let (said, part) = match (usage, spent) {
            (None, _) => (String::new(), None),
            (Some(_), None) => (NO_SPENT.to_owned(), None),
            _ => (said, part),
        };
        let text = named(div().id(("spent", key.len() as u32)), Role::Label, said.clone()).child(said);
        let meter = div().flex().flex_col().gap(px(4.)).w(px(132.)).min_w(px(90.)).flex_shrink(1.);
        let text = div().text_size(px(size::SMALL)).text_color(c.dim).child(text);
        Some(meter.child(super::usage::bar(part, Age::Fresh, None, c)).child(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spending_is_told_next_to_each_cap_and_nothing_is_said_plainly() {
        let task = Task { issue: "shop-3".into(), number: "3".into(), tokens: 4_200_000, micros: 9_400_000 };
        let spent = Spent { task: Some(task), bug: None, run: Some(21_000_000), day: 34_000_000 };
        let at = |key, cap| spent_at(key, &spent, cap, Some(3)).expect("потолок");
        assert_eq!(at("queue.cap_tokens", Some(20)), ("Задача 3: уже 4,2 млн".into(), Some(0.21)));
        assert_eq!(at("queue.cap", Some(40)).0, "Задача 3: уже $9,4");
        assert_eq!(at("queue.cap_tokens_bug", Some(20)).0, NO_BUGS);
        assert_eq!(at("queue.budget", None), ("Этот запуск: $21".into(), None));
        assert_eq!(at("queue.day_budget", Some(100)), ("Сегодня: $34".into(), Some(0.34)));
        let none = spent_at("queue.budget", &Spent::default(), None, None).expect("потолок");
        assert_eq!(none.0, NO_RUNS);
        assert_eq!(spent_at("queue.pace", &spent, None, None), None);
    }
}
