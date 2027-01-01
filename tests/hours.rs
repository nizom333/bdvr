//! Часы недели: разбор, запись и счёт по местным часам — без часов компьютера.

use bdvr::hours::{self, Habits, Week};
use bdvr::settings::{self, Layer, Origin};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

fn week(text: &str) -> Week {
    text.parse().unwrap()
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

/// Миг, когда в поясе на часах это время.
fn at(text: &str, zone: &TimeZone) -> Timestamp {
    let time: DateTime = text.parse().unwrap();
    zone.to_timestamp(time).unwrap()
}

fn layer(origin: Origin, text: &str) -> Layer {
    settings::layer(origin, text).0
}

#[test]
fn a_week_is_written_one_way_and_reads_back_the_same() {
    for (typed, written) in [
        ("23-9", "23-9"),
        ("mon-sun 0-24", "0-24"),
        ("ПН-ПТ 23-9", "mon-fri 23-9"),
        ("mon-fri 9-12, mon-fri 14-18", "mon-fri 9-12, mon-fri 14-18"),
        ("fri-mon 8-10", "mon 8-10, fri-sun 8-10"),
        ("sun 22-3", "sun 22-3"),
        ("mon-fri 23-9, sat-sun 0-24", "mon-thu 23-9, fri 23-24, sat-sun 0-24"),
        ("sat 10-12,  sat 11-15", "sat 10-15"),
        ("sat 22-0", "sat 22-24"),
    ] {
        assert_eq!(week(typed).to_string(), written, "{typed}");
        assert_eq!(week(written), week(typed), "{typed}");
    }
    assert_eq!(week("0-24"), Week::ALWAYS);
}

#[test]
fn what_is_not_hours_is_refused() {
    for bad in ["", " ", "9", "9-9", "0-25", "24-3", "-1-5", "mon", "funday 1-2", "mon 1-2 3-4", "1-2,", "9:30-12"] {
        assert!(bad.parse::<Week>().is_err(), "{bad:?}");
    }
}

#[test]
fn closed_hours_name_the_next_opening() {
    let tashkent = zone("Asia/Tashkent");
    // 2 января 2027 — суббота.
    for (hours, now, opens) in [
        ("23-9", "2027-01-02T12:30", Some("2027-01-02T23:00")),
        ("23-9", "2027-01-02T09:00", Some("2027-01-02T23:00")),
        ("23-9", "2027-01-02T08:59:59", None),
        ("23-9", "2027-01-02T23:00", None),
        ("mon-fri 23-9", "2027-01-02T10:00", Some("2027-01-04T23:00")),
        ("mon-fri 23-9", "2027-01-02T08:00", None),
        ("sat 9-10", "2027-01-02T10:00", Some("2027-01-09T09:00")),
    ] {
        let found = week(hours).closed_until(at(now, &tashkent), &tashkent);
        assert_eq!(found, opens.map(|t| at(t, &tashkent)), "{hours} {now}");
    }
}

#[test]
fn a_clock_change_and_a_move_do_not_shift_the_hours() {
    // В Берлине 28.03.2027 в 02:00 часы переводят на 03:00, 31.10.2027 в 03:00 — на 02:00.
    let berlin = zone("Europe/Berlin");
    for evening in ["2027-03-27T20:00", "2027-03-28T20:00", "2027-10-30T20:00", "2027-10-31T20:00"] {
        let now = at(evening, &berlin);
        let opens = week("23-9").closed_until(now, &berlin).unwrap();
        assert_eq!(opens, at(&evening.replace("T20", "T23"), &berlin));
    }
    assert!(week("23-9").closed_until(at("2027-03-28T09:00", &berlin), &berlin).is_some());
    assert_eq!(week("23-9").closed_until(at("2027-03-28T08:59", &berlin), &berlin), None);
    // Часа, который перевод пропустил, в этот день нет, а начатый им отрезок начинается сразу после.
    let night = at("2027-03-28T01:30", &berlin);
    assert_eq!(week("2-3").closed_until(night, &berlin), Some(at("2027-03-29T02:00", &berlin)));
    assert_eq!(week("2-5").closed_until(night, &berlin), Some(at("2027-03-28T03:00", &berlin)));
    // Единственный час недели выпал.
    assert_eq!(week("sun 2-3").closed_until(night, &berlin), Some(at("2027-04-04T02:00", &berlin)));
    // В другом поясе — те же часы на стене.
    let now: Timestamp = "2027-01-02T19:00:00Z".parse().unwrap();
    assert_eq!(week("23-9").closed_until(now, &zone("Asia/Tashkent")), None);
    assert_eq!(week("23-9").closed_until(now, &berlin), Some(at("2027-01-02T23:00", &berlin)));
}

#[test]
fn a_queue_begins_itself_once_in_its_hours() {
    let tashkent = zone("Asia/Tashkent");
    let files = |text| [layer(Origin::Person, text)];
    let on = files(r#"{"queue":{"hours":"23-9","auto_start":true}}"#);
    let turn = |layers: &[Layer], last, now| hours::turn(layers, last, at(now, &tashkent), &tashkent);
    let opened: DateTime = "2027-01-02T23:00".parse().unwrap();

    assert_eq!(turn(&on, None, "2027-01-02T22:59"), None, "часы ещё не начались");
    assert_eq!(turn(&on, None, "2027-01-02T23:00"), Some(opened));
    assert_eq!(turn(&on, None, "2027-01-03T06:20"), Some(opened), "Mac проспал начало");
    assert_eq!(turn(&on, Some(opened), "2027-01-03T06:20"), None, "в эти часы уже начинала");
    assert_eq!(turn(&on, Some(opened), "2027-01-03T23:05"), Some("2027-01-03T23:00".parse().unwrap()));
    // Перелёт на запад: тот же вечер наступает снова.
    let berlin = zone("Europe/Berlin");
    assert_eq!(hours::turn(&on, Some(opened), at("2027-01-02T23:30", &berlin), &berlin), None);

    assert_eq!(turn(&files(r#"{"queue":{"hours":"23-9"}}"#), None, "2027-01-02T23:00"), None, "не просили");
    assert_eq!(turn(&files(r#"{"queue":{"auto_start":true}}"#), None, "2027-01-02T23:00"), None, "часов нет");
    let whole = files(r#"{"queue":{"hours":"0-24","auto_start":true}}"#);
    assert_eq!(turn(&whole, None, "2027-01-02T23:00"), None, "первого часа у круглых суток нет");
    // Файл проекта может только запретить.
    let asks = r#"{"queue":{"auto_start":true}}"#;
    let project = [layer(Origin::Project, asks), layer(Origin::Person, r#"{"queue":{"hours":"23-9"}}"#)];
    assert_eq!(turn(&project, None, "2027-01-02T23:00"), None);
    let forbids = [layer(Origin::Project, r#"{"queue":{"auto_start":false}}"#), on[0].clone()];
    assert_eq!(turn(&forbids, None, "2027-01-02T23:00"), None);
}

#[test]
fn the_morning_digest_comes_once_a_day_and_only_in_the_morning() {
    let tashkent = zone("Asia/Tashkent");
    let on = [layer(Origin::Person, r#"{"queue":{"digest_at":"08:30"}}"#)];
    let due = |layers: &[Layer], last: Option<&str>, now| {
        let last = last.map(|day| day.parse().unwrap());
        hours::morning(layers, last, at(now, &tashkent), &tashkent).map(|day| day.to_string())
    };
    let today = Some("2027-01-02".to_owned());
    assert_eq!(due(&on, None, "2027-01-02T08:29"), None);
    assert_eq!(due(&on, Some("2027-01-01"), "2027-01-02T08:30"), today);
    assert_eq!(due(&on, None, "2027-01-02T11:00"), today, "Mac проспал");
    assert_eq!(due(&on, Some("2027-01-02"), "2027-01-02T08:31"), None, "уже прислали");
    assert_eq!(due(&on, None, "2027-01-02T20:00"), None, "вечером это не утро");
    assert_eq!(due(&[], None, "2027-01-02T08:30"), None, "не просили");
    let project = [layer(Origin::Project, r#"{"queue":{"digest_at":"08:30"}}"#)];
    assert_eq!(due(&project, None, "2027-01-02T08:30"), None, "чужой проект уведомлений не включает");
}

#[test]
fn a_project_cannot_hide_questions_or_keep_the_computer_awake() {
    let asks = |habits: &str| layer(Origin::Project, &format!(r#"{{"queue":{habits}}}"#));
    let plain = Habits::default();
    assert!(!plain.hold && plain.awake && !plain.plugged, "без настроек — как раньше");
    assert_eq!(Habits::of(&[]), plain);
    assert_eq!(Habits::of(&[asks(r#"{"hold_questions":true,"present":"9-18"}"#)]), plain);
    let strict = Habits::of(&[asks(r#"{"awake":false,"plugged":true}"#)]);
    assert!(!strict.awake && strict.plugged);
}
