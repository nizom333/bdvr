//! Лимиты подписки: сколько потрачено и не тратится ли быстрее времени.
//!
//! Цифры даёт `claude -p /usage`: это команда самой программы, модель её не видит, и токенов
//! она не стоит. Линия темпа — доля окна, которая уже прошла: к середине недели нормально
//! потратить половину недельного лимита.

use anyhow::{Context, Result, ensure};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan, Unit};
use serde::{Deserialize, Serialize};

/// На сколько процентов можно обогнать линию: в начале окна она на нуле.
pub const SLACK: f64 = 10.0;

/// Через сколько показание лимитов считается устаревшим и снимается заново.
pub const STALE: SignedDuration = SignedDuration::from_mins(30);

/// С какого процента лимит считается потраченным: начатое на последнем проценте оборвётся.
pub const SPENT: f64 = 99.0;

/// Сколько ждать после сброса: часы сервера и компьютера расходятся.
const AFTER_RESET: SignedDuration = SignedDuration::from_mins(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Span {
    Session,
    Week,
}

impl Span {
    fn length(self) -> SignedDuration {
        match self {
            Self::Session => SignedDuration::from_hours(5),
            Self::Week => SignedDuration::from_hours(7 * 24),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Session => "5 часов",
            Self::Week => "неделя",
        }
    }
}

/// Одно окно лимита.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub span: Span,
    /// Модель, если лимит только её.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub used: f64,
    pub resets: Timestamp,
}

impl Window {
    pub fn name(&self) -> String {
        self.model.as_ref().map_or_else(|| self.span.label().to_owned(), |m| format!("{}, {m}", self.span.label()))
    }

    /// Касается ли окно сессий модели `model` (`None` — модель аккаунта, неизвестна).
    pub fn covers(&self, model: Option<&str>) -> bool {
        let model = model.unwrap_or_default().to_lowercase();
        self.model.as_ref().is_none_or(|m| model.contains(&m.to_lowercase()))
    }

    /// Сколько процентов потратить к `now` нормально.
    pub fn line(&self, now: Timestamp) -> f64 {
        let whole = self.span.length().as_secs_f64();
        let left = self.resets.duration_since(now).as_secs_f64().clamp(0.0, whole);
        100.0 * (1.0 - left / whole)
    }

    /// Когда линия темпа догонит потраченное; `None` — уже догнала.
    fn catches_up(&self, now: Timestamp) -> Option<Timestamp> {
        let ahead = self.used - SLACK - self.line(now);
        if ahead <= 0.0 || self.resets <= now {
            return None;
        }
        let wait = SignedDuration::from_secs_f64(self.span.length().as_secs_f64() * ahead / 100.0);
        Some((now + wait).min(self.resets))
    }
}

/// Почему лимит пока не даёт начать новую задачу.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Spent,
    WeekLimit,
    Pace,
}

/// Окно, из-за которого новая задача ждёт, и до какого времени.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub cause: Cause,
    pub window: Window,
    pub until: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    /// `None` — свободно.
    pub block: Option<Block>,
    /// Потраченным лимитом или пределом недели держат только окна моделей: ждать ли задаче,
    /// решает её модель, и неизвестную стоит спросить у оценщика. Темп ради этого не спрашивают.
    pub by_model: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Limits(pub Vec<Window>);

impl Limits {
    /// Окна, которые касаются сессий модели `model` (`None` — модель аккаунта, неизвестна).
    pub fn of_model(&self, model: Option<&str>) -> Self {
        Self(self.0.iter().filter(|w| w.covers(model)).cloned().collect())
    }

    /// Можно ли начать новую задачу модели `model`. Из нескольких причин — самая долгая, при
    /// равном сроке: потрачен, предел недели, темп.
    pub fn verdict(&self, model: Option<&str>, week_limit: u32, pace: bool, now: Timestamp) -> Verdict {
        let hard = |l: &Self| l.spent_until(now).is_some() || l.over(week_limit, now).next().is_some();
        let by_model = hard(self) && !hard(&self.of_model(None));
        let own = self.of_model(model);
        let ahead = own.ahead_until(now).filter(|_| pace).map(|(w, at)| (Cause::Pace, w, at));
        let week = own.over(week_limit, now).max_by_key(|(_, at)| *at).map(|(w, at)| (Cause::WeekLimit, w, at));
        let spent = own.spent_until(now).map(|(w, at)| (Cause::Spent, w, at));
        // `max_by_key` из равных берёт последнюю.
        let longest = ahead.into_iter().chain(week).chain(spent).max_by_key(|(_, _, at)| *at);
        let block = longest.map(|(cause, window, at)| {
            // Срок темпа считается в дробях и без округления дрожал бы от вызова к вызову.
            let until = at.round(Unit::Second).unwrap_or(at);
            Block { cause, window: window.clone(), until }
        });
        Verdict { block, by_model }
    }

    /// Лимит потрачен: до какого времени ничего не запускать и не продолжать.
    pub fn spent_until(&self, now: Timestamp) -> Option<(&Window, Timestamp)> {
        self.0
            .iter()
            .filter(|w| w.used >= SPENT && w.resets + AFTER_RESET > now)
            .map(|w| (w, w.resets + AFTER_RESET))
            .max_by_key(|(_, at)| *at)
    }

    /// Недельные окна, дошедшие до предела человека (в процентах): до их сброса новых задач не
    /// начинать. Начатые это не держит.
    pub fn over(&self, week_limit: u32, now: Timestamp) -> impl Iterator<Item = (&Window, Timestamp)> {
        let limit = f64::from(week_limit);
        self.0
            .iter()
            .filter(move |w| w.span == Span::Week && w.used >= limit && w.resets + AFTER_RESET > now)
            .map(|w| (w, w.resets + AFTER_RESET))
    }

    /// Тратится быстрее времени: до какого времени не начинать новых задач.
    pub fn ahead_until(&self, now: Timestamp) -> Option<(&Window, Timestamp)> {
        self.0.iter().filter_map(|w| Some((w, w.catches_up(now)?))).max_by_key(|(_, at)| *at)
    }
}

/// Разбирает ответ `claude -p /usage --output-format json`.
pub fn parse(out: &str, now: Timestamp) -> Result<Limits> {
    #[derive(Deserialize)]
    struct Answer {
        result: String,
    }
    let answer: Answer = serde_json::from_str(out).context("claude /usage: непонятный ответ")?;
    let windows: Vec<Window> = answer.result.lines().filter_map(|l| window(l, now)).collect();
    ensure!(!windows.is_empty(), "claude /usage не назвал лимитов");
    Ok(Limits(windows))
}

/// «Current week (all models): 20% used · day 1 of 7 · resets Dec 26 at 11am (Asia/Tashkent)».
fn window(line: &str, now: Timestamp) -> Option<Window> {
    let (head, rest) = line.trim().strip_prefix("Current ")?.split_once(':')?;
    let (span, scope) = match head.split_once(" (") {
        Some((span, scope)) => (span, scope.trim_end_matches(')')),
        None => (head, "all models"),
    };
    let span = match span {
        "session" => Span::Session,
        "week" => Span::Week,
        _ => return None,
    };
    Some(Window {
        span,
        model: (scope != "all models").then(|| scope.trim_end_matches(" only").to_owned()),
        used: rest.split_once("% used")?.0.trim().parse().ok()?,
        resets: reset(rest.split_once("resets ")?.1, now)?,
    })
}

/// «Dec 26 at 11am (Asia/Tashkent)», «3:45pm (Asia/Tashkent)»: ближайшее такое время после `now`.
pub fn reset(text: &str, now: Timestamp) -> Option<Timestamp> {
    let (when, zone) = match text.split_once(" (") {
        Some((when, rest)) => (when, TimeZone::get(rest.split(')').next()?).ok()?),
        None => (text, TimeZone::system()),
    };
    let here = now.to_zoned_datetime(zone.clone());
    let (day, clock) = match when.trim().split_once(" at ") {
        Some((day, clock)) => (Some(day), clock),
        None => (None, when.trim()),
    };
    let time = clock_time(clock.trim())?;
    let at = |date: Date| Some(date.to_datetime(time).to_zoned_datetime(zone.clone()).ok()?.timestamp());
    let Some(day) = day else {
        let today = at(here.date())?;
        return if today > now { Some(today) } else { at(here.date().tomorrow().ok()?) };
    };
    let (month, number) = day.split_once(' ')?;
    let date = Date::strptime("%b %d %Y", format!("{month} {number} {}", here.year())).ok()?;
    // Декабрь → январь.
    if date < here.date() { at(date.checked_add(1.year()).ok()?) } else { at(date) }
}

/// «11am», «3:45pm».
fn clock_time(text: &str) -> Option<Time> {
    let (digits, noon) = match text.strip_suffix("am") {
        Some(d) => (d, 0),
        None => (text.strip_suffix("pm")?, 12),
    };
    let (hour, minute) = digits.trim().split_once(':').unwrap_or((digits.trim(), "0"));
    let hour: i8 = hour.parse().ok()?;
    if !(1..=12).contains(&hour) {
        return None;
    }
    Time::new(hour % 12 + noon, minute.parse().ok()?, 0, 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn answer(text: &str) -> String {
        serde_json::json!({"type": "result", "num_turns": 0, "result": text}).to_string()
    }

    /// Настоящий ответ Claude Code 2.1.353, строка сессии — по тому же образцу.
    const USAGE: &str = "You are currently using your subscription to power your Claude Code usage\n\n\
        Current session: 42% used · resets 3:45am (Asia/Tashkent)\n\
        Current week (all models): 20% used · day 1 of 7 · resets Dec 26 at 11am (Asia/Tashkent)\n\
        Current week (Fable): 0% used · resets Dec 26 at 11am (Asia/Tashkent)\n\n\
        What's contributing to your usage?\n  51%  Start fresh when you switch tasks";

    #[test]
    fn reads_the_real_answer() {
        let now = t("2026-12-19T20:30:00Z"); // 01:30 в Ташкенте
        let Limits(w) = parse(&answer(USAGE), now).unwrap();
        assert_eq!(w.len(), 3);
        assert_eq!((w[0].span, w[0].used, w[0].resets), (Span::Session, 42.0, t("2026-12-19T22:45:00Z")));
        assert_eq!((w[1].span, w[1].used, w[1].resets), (Span::Week, 20.0, t("2026-12-26T06:00:00Z")));
        assert_eq!(w[2].model.as_deref(), Some("Fable"));
        let sonnet = window("Current week (Sonnet only): 5% used · resets 1am (UTC)", now).unwrap();
        assert_eq!(sonnet.model.as_deref(), Some("Sonnet"));
        assert!((w[1].line(now) - 8.6).abs() < 0.1, "{}", w[1].line(now));
        assert!(parse(&answer("You are using an API key"), now).is_err());
        assert!(parse("boom", now).is_err());
    }

    #[test]
    fn reset_is_the_next_such_moment() {
        assert_eq!(reset("1am (UTC)", t("2026-12-19T20:00:00Z")), Some(t("2026-12-20T01:00:00Z")));
        assert_eq!(reset("12pm (UTC)", t("2026-12-19T08:00:00Z")), Some(t("2026-12-19T12:00:00Z")));
        assert_eq!(reset("12am (UTC)", t("2026-12-19T08:00:00Z")), Some(t("2026-12-20T00:00:00Z")));
        assert_eq!(reset("Jan 2 at 9am (UTC)", t("2026-12-30T08:00:00Z")), Some(t("2027-01-02T09:00:00Z")));
        for bad in ["", "soon", "13pm (UTC)", "9am (Nowhere/City)"] {
            assert_eq!(reset(bad, t("2026-12-30T08:00:00Z")), None, "{bad:?}");
        }
    }

    #[test]
    fn scoped_limit_counts_only_for_its_model() {
        let now = t("2026-12-19T20:30:00Z");
        let all = parse(&answer(USAGE), now).unwrap();
        assert_eq!(all.of_model(None).0.len(), 2);
        assert_eq!(all.of_model(Some("opus")).0.len(), 2);
        assert_eq!(all.of_model(Some("claude-fable-5-2")).0.len(), 3);
    }

    #[test]
    fn week_limit_is_crossed_by_week_windows_only() {
        let now = t("2026-12-20T00:00:00Z");
        let resets = t("2026-12-26T00:00:00Z");
        let one = |span, used| Limits(vec![Window { span, model: None, used, resets }]);
        let over = |limits: &Limits, now| limits.over(85, now).count();
        assert_eq!(over(&one(Span::Week, 84.9), now), 0);
        assert_eq!(over(&one(Span::Week, 85.0), now), 1);
        assert_eq!(over(&one(Span::Session, 100.0), now), 0);
        assert_eq!(over(&one(Span::Week, 100.0), resets + AFTER_RESET), 0, "после сброса старая цифра не держит");
    }

    #[test]
    fn verdict_names_the_longest_reason() {
        use Cause::{Pace, Spent, WeekLimit};
        // Прошли сутки недели и час пятичасового окна.
        let now = t("2026-12-20T00:00:00Z");
        let week_ends = t("2026-12-26T00:00:00Z");
        let five_ends = now + SignedDuration::from_hours(4);
        let week = |model: Option<&str>, used| Window {
            span: Span::Week,
            model: model.map(str::to_owned),
            used,
            resets: week_ends,
        };
        let five = |used| Window { span: Span::Session, model: None, used, resets: five_ends };
        // Темп недели на 60%: линия догонит за 7 × (60 − 10 − 100/7) / 100 суток.
        let paced = t("2026-12-22T12:00:00Z");
        // Окна, модель задачи, темп — что держит и зависит ли ответ от модели.
        type Case<'a> = (Vec<Window>, Option<&'a str>, bool, Option<(Cause, Span, Timestamp)>, bool);
        let cases: [Case; 13] = [
            (vec![], None, true, None, false),
            (vec![week(None, 20.0), five(20.0)], None, true, None, false),
            (vec![five(100.0)], None, false, Some((Spent, Span::Session, five_ends + AFTER_RESET)), false),
            (vec![week(None, 85.0)], None, false, Some((WeekLimit, Span::Week, week_ends + AFTER_RESET)), false),
            (vec![week(None, 60.0)], None, false, None, false),
            (vec![week(None, 60.0)], None, true, Some((Pace, Span::Week, paced)), false),
            // Темп дольше потраченных пяти часов.
            (vec![five(100.0), week(None, 60.0)], None, true, Some((Pace, Span::Week, paced)), false),
            // Предел недели дольше потраченных пяти часов.
            (
                vec![five(100.0), week(None, 90.0)],
                None,
                false,
                Some((WeekLimit, Span::Week, week_ends + AFTER_RESET)),
                false,
            ),
            // Равный срок: потрачен раньше предела.
            (vec![week(None, 100.0)], None, true, Some((Spent, Span::Week, week_ends + AFTER_RESET)), false),
            (vec![week(Some("Fable"), 90.0)], None, false, None, true),
            (vec![week(Some("Fable"), 90.0)], Some("opus"), false, None, true),
            (
                vec![week(Some("Fable"), 90.0)],
                Some("claude-fable-5-2"),
                false,
                Some((WeekLimit, Span::Week, week_ends + AFTER_RESET)),
                true,
            ),
            // Темп окна модели оценщика не зовёт.
            (vec![week(Some("Fable"), 60.0)], None, true, None, false),
        ];
        for (i, (windows, model, pace, block, by_model)) in cases.into_iter().enumerate() {
            let got = Limits(windows).verdict(model, 85, pace, now);
            assert_eq!(got.block.map(|b| (b.cause, b.window.span, b.until)), block, "случай {i}");
            assert_eq!(got.by_model, by_model, "случай {i}");
        }
        let later = Limits(vec![week(None, 100.0)]).verdict(None, 85, true, week_ends + AFTER_RESET);
        assert_eq!(later.block, None, "после сброса старая цифра не держит");
    }

    #[test]
    fn line_catches_up_with_spending() {
        // Прошли сутки недели: линия на 14,3%, с запасом можно 24,3%.
        let resets = t("2026-12-26T00:00:00Z");
        let now = t("2026-12-20T00:00:00Z");
        let week = |used| Limits(vec![Window { span: Span::Week, model: None, used, resets }]);
        assert!(week(24.0).ahead_until(now).is_none());
        let (_, at) = week(50.0).ahead_until(now).map(|(w, at)| (w.clone(), at)).unwrap();
        assert!(week(50.0).ahead_until(at + SignedDuration::from_secs(1)).is_none(), "в обещанное время можно: {at}");
        assert!(week(50.0).ahead_until(at - SignedDuration::from_mins(1)).is_some());
        assert!(week(50.0).spent_until(now).is_none());
        let spent = week(100.0);
        assert_eq!(spent.spent_until(now).unwrap().1, resets + AFTER_RESET);
        assert!(spent.spent_until(resets + AFTER_RESET).is_none(), "после сброса старая цифра не держит");
        assert!(spent.ahead_until(resets).is_none());
    }
}
