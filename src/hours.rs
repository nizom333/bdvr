//! Часы недели: когда очередь берёт новые задачи и когда человек на месте. Часов компьютера модуль не читает:
//! время и пояс приходят снаружи. Счёт идёт по местным часам на стене, поэтому перевод часов и переезд
//! в другой пояс расписание не сдвигают.

use std::fmt;
use std::str::FromStr;

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use serde::{Deserialize, Serialize};

use crate::settings::{self, Layer, Value};

pub const HOURS: &str = "queue.hours";
pub const PRESENT: &str = "queue.present";
pub const AUTO_START: &str = "queue.auto_start";
pub const DIGEST_AT: &str = "queue.digest_at";
pub const HOLD_QUESTIONS: &str = "queue.hold_questions";
pub const AWAKE: &str = "queue.awake";
pub const PLUGGED: &str = "queue.plugged";

/// Запись доски: начало часов, в которые очередь уже начинала сама. По часам на стене: в другом поясе тот же
/// вечер второй раз не настанет.
pub const WOKEN: &str = "woken";

/// Запись доски: день, итоги которого уже прислали.
pub const MORNING: &str = "morning";

/// Сколько часов после назначенного времени итоги ещё утренние: Mac проснулся позже или время задали днём.
const MORNING_LASTS: i64 = 6;

const DAYS: [[&str; 2]; 7] =
    [["mon", "пн"], ["tue", "вт"], ["wed", "ср"], ["thu", "чт"], ["fri", "пт"], ["sat", "сб"], ["sun", "вс"]];
const DAY: usize = 24;
const ALL_DAY: u32 = (1 << DAY) - 1;
/// Часов в неделе: дальше искать незачем.
const WEEK: i64 = 7 * 24;

/// Отмеченные часы недели: по дням с понедельника, бит — час.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Week([u32; 7]);

/// Что очередь делает, глядя на часы человека и на компьютер. Каждое выключается само по себе.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    /// `queue.present`: когда человек на месте.
    pub present: Week,
    /// `queue.hold_questions`: вопросы копить, пока его нет.
    pub hold: bool,
    /// `queue.awake`: не давать компьютеру уснуть.
    pub awake: bool,
    /// `queue.plugged`: без розетки новых задач не брать.
    pub plugged: bool,
}

impl Default for Habits {
    fn default() -> Self {
        Self { present: Week::ALWAYS, hold: false, awake: true, plugged: false }
    }
}

impl Habits {
    pub fn of(layers: &[Layer]) -> Self {
        let on = |key: &str| settings::find(key).is_ok_and(|e| settings::resolve(e, layers).0.on());
        Self { present: Week::of(PRESENT, layers), hold: on(HOLD_QUESTIONS), awake: on(AWAKE), plugged: on(PLUGGED) }
    }

    /// Копить ли вопрос, заданный в этот миг: человека тогда нет на месте.
    pub fn holds(&self, at: Timestamp, zone: &TimeZone) -> bool {
        self.hold && self.present.closed_until(at, zone).is_some()
    }
}

impl Week {
    /// Без расписания: в любое время.
    pub const ALWAYS: Self = Self([ALL_DAY; 7]);
    /// Ни одного часа; настройкой не записывается: без отрезков текста нет.
    pub const NEVER: Self = Self([0; 7]);

    /// Отмечен ли час; день — с нуля от понедельника.
    pub fn marked(self, day: usize, hour: usize) -> bool {
        self.0[day] & 1 << hour != 0
    }

    pub fn mark(&mut self, day: usize, hour: usize, on: bool) {
        match on {
            true => self.0[day] |= 1 << hour,
            false => self.0[day] &= !(1 << hour),
        }
    }

    /// Часы из настройки `key`; не задана — в любое время.
    pub fn of(key: &str, layers: &[Layer]) -> Self {
        let value = settings::find(key).map_or(Value::Unset, |e| settings::resolve(e, layers).0);
        value.text().and_then(|text| text.parse().ok()).unwrap_or_default()
    }

    /// Как записать в настройку.
    pub fn value(self) -> Value {
        if self == Self::ALWAYS { Value::Unset } else { Value::Text(self.to_string().into()) }
    }

    fn has(self, at: DateTime) -> bool {
        self.0[day(at.weekday())] & 1 << at.hour() != 0
    }

    /// Когда отмеченный час настанет; `None` — он идёт сейчас.
    pub fn closed_until(self, now: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        let hour = hour(now, zone);
        if self.has(hour) {
            return None;
        }
        // Лишние сутки — на ту неделю, где единственный отмеченный час выпал при переводе часов.
        (1..=WEEK + 24).find_map(|n| {
            let at = instant(hour.checked_add(n.hours()).ok()?, zone)?;
            // Час, пропущенный переводом, начинается позже и может оказаться уже не отмеченным.
            (at > now && self.has(hour_of(&at.to_zoned_datetime(zone.clone())))).then_some(at)
        })
    }

    /// Начало нынешних часов, по часам на стене; `None` — час не отмечен или расписание круглосуточное.
    pub fn since(self, now: Timestamp, zone: &TimeZone) -> Option<DateTime> {
        let hour = hour(now, zone);
        if !self.has(hour) {
            return None;
        }
        let back = |n: i64| hour.checked_sub(n.hours()).ok();
        (1..=WEEK).find(|&n| back(n).is_some_and(|at| !self.has(at))).and_then(|n| back(n - 1))
    }

    /// Отрезки дня: начало и конец; конец не позже начала — уже завтра.
    fn ranges(self, day: usize) -> Vec<(usize, usize)> {
        let runs = |day: usize| {
            let on = move |h: usize| self.0[day] & 1 << h != 0;
            let starts = (0..DAY).filter(move |&h| on(h) && (h == 0 || !on(h - 1)));
            starts.map(move |from| (from, (from..DAY).find(|&h| !on(h)).unwrap_or(DAY))).collect::<Vec<_>>()
        };
        let (before, after) = (runs((day + 6) % 7), runs((day + 1) % 7));
        // Ночь пишется одним отрезком у того дня, в который началась.
        let night = |evening: Option<&(usize, usize)>, morning: Option<&(usize, usize)>| {
            let (from, _) = evening.filter(|(_, to)| *to == DAY)?;
            let (_, to) = morning.filter(|(start, _)| *start == 0)?;
            (to < from).then_some(*to)
        };
        let mut own = runs(day);
        let late = night(own.last(), after.first());
        let early = night(before.last(), own.first()).is_some();
        if let (Some(to), Some(last)) = (late, own.last_mut()) {
            last.1 = to;
        }
        if early {
            own.remove(0);
        }
        own
    }
}

impl Default for Week {
    fn default() -> Self {
        Self::ALWAYS
    }
}

/// Отрезки через запятую: `mon-fri 23-9, sat 0-24`. Без дней — каждый день.
impl FromStr for Week {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let bad = || format!("не часы недели: «{text}»");
        let mut week = Self([0; 7]);
        for item in text.split(',') {
            let words: Vec<&str> = item.split_whitespace().collect();
            let (days, hours) = match words[..] {
                [hours] => ("mon-sun", hours),
                [days, hours] => (days, hours),
                _ => return Err(bad()),
            };
            let (first, last) = days.split_once('-').unwrap_or((days, days));
            let (first, last) = named(first).zip(named(last)).ok_or_else(bad)?;
            let number = |text: &str| text.parse().ok().filter(|h: &usize| *h <= DAY);
            let (from, to) = hours.split_once('-').ok_or_else(bad)?;
            let (from, to) = number(from).zip(number(to)).ok_or_else(bad)?;
            if from == to || from == DAY {
                return Err(bad());
            }
            for day in (first..).take((last + 7 - first) % 7 + 1) {
                let end = if to > from { to } else { DAY + to };
                for hour in from..end {
                    week.0[(day + hour / DAY) % 7] |= 1 << (hour % DAY);
                }
            }
        }
        Ok(week)
    }
}

impl fmt::Display for Week {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let days: Vec<_> = (0..7).map(|day| self.ranges(day)).collect();
        let mut items = Vec::new();
        let mut day = 0;
        while day < 7 {
            let same = days[day..].iter().take_while(|ranges| **ranges == days[day]).count();
            let (first, last) = (DAYS[day][0], DAYS[day + same - 1][0]);
            let name = match same {
                7 => String::new(),
                1 => format!("{first} "),
                _ => format!("{first}-{last} "),
            };
            items.extend(days[day].iter().map(|(from, to)| format!("{name}{from}-{to}")));
            day += same;
        }
        f.write_str(&items.join(", "))
    }
}

impl TryFrom<String> for Week {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Week> for String {
    fn from(week: Week) -> Self {
        week.to_string()
    }
}

/// Время суток «ЧЧ:ММ»; `None` — написано не оно.
pub fn clock(text: &str) -> Option<Time> {
    let (hour, minute) = text.split_once(':')?;
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if !(1..=2).contains(&hour.len()) || minute.len() != 2 || !digits(hour) || !digits(minute) {
        return None;
    }
    Time::new(hour.parse().ok()?, minute.parse().ok()?, 0, 0).ok()
}

/// Пора ли прислать утренние итоги: день, которым их отметить. `last` — день прежних.
pub fn morning(layers: &[Layer], last: Option<Date>, now: Timestamp, zone: &TimeZone) -> Option<Date> {
    let entry = settings::find(DIGEST_AT).ok()?;
    let at = clock(settings::resolve(entry, layers).0.text()?)?;
    let now = zone.to_datetime(now);
    let today = now.date();
    let from = today.to_datetime(at);
    let on = from <= now && now < from.saturating_add(MORNING_LASTS.hours());
    // Перелёт на запад: прошедший день второго раза не даёт.
    (on && last.is_none_or(|last| last < today)).then_some(today)
}

/// Пора ли очереди начать самой: начало часов, в которые она этого ещё не делала. `last` — запись [`WOKEN`].
/// У круглосуточной очереди первого часа нет, и сама она не начинает.
pub fn turn(layers: &[Layer], last: Option<DateTime>, now: Timestamp, zone: &TimeZone) -> Option<DateTime> {
    let on = settings::find(AUTO_START).is_ok_and(|e| settings::resolve(e, layers).0.on());
    let since = on.then(|| Week::of(HOURS, layers).since(now, zone)).flatten()?;
    (last != Some(since)).then_some(since)
}

fn named(text: &str) -> Option<usize> {
    let text = text.to_lowercase();
    DAYS.iter().position(|names| names.contains(&text.as_str()))
}

fn day(weekday: Weekday) -> usize {
    usize::from(weekday.to_monday_zero_offset().unsigned_abs())
}

fn hour(at: Timestamp, zone: &TimeZone) -> DateTime {
    hour_of(&at.to_zoned_datetime(zone.clone()))
}

fn hour_of(at: &ZonedDateTime) -> DateTime {
    at.date().at(at.hour(), 0, 0, 0)
}

/// Когда часы на стене покажут это время. Пропущенное переводом наступает сразу после него.
fn instant(at: DateTime, zone: &TimeZone) -> Option<Timestamp> {
    zone.to_ambiguous_timestamp(at).compatible().ok()
}
