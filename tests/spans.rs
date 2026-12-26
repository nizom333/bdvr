//! Раскладка времени задачи: без запуска Claude.

use bdvr::spans::{Mark, Phase, Split, left, split};
use bdvr::words;
use jiff::{SignedDuration, Timestamp};

fn t(minutes: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + minutes * 60).unwrap()
}

fn m(minutes: i64) -> SignedDuration {
    SignedDuration::from_mins(minutes)
}

fn mark(at: i64, phase: Phase) -> Mark {
    Mark { at: t(at), phase }
}

fn whole(s: &Split) -> SignedDuration {
    s.works + s.checks + s.limit + s.human + s.silent
}

#[test]
fn time_is_split_by_phases_and_adds_up() {
    let marks = [
        mark(10, Phase::Silent),
        mark(17, Phase::Works),
        mark(20, Phase::Human),
        mark(50, Phase::Limit),
        mark(65, Phase::Checks),
    ];
    let s = split(&marks, &[], t(0), t(70));
    assert_eq!((s.works, s.silent, s.human, s.limit, s.checks), (m(13), m(7), m(30), m(15), m(5)));
    assert_eq!(whole(&s), m(70));
    assert_eq!(s.most(), Some((Phase::Human, m(30))));
}

#[test]
fn acceptance_is_part_of_the_checks() {
    let marks = [mark(0, Phase::Works), mark(10, Phase::Checks), mark(15, Phase::Accept)];
    let s = split(&marks, &[], t(0), t(20));
    assert_eq!((s.works, s.checks, whole(&s)), (m(10), m(10), m(20)));
}

#[test]
fn sleep_is_not_counted_and_is_named_apart() {
    let marks = [mark(0, Phase::Works), mark(30, Phase::Checks)];
    // Сон на стыке фаз, за краем задачи и записанный дважды.
    let sleeps = [(t(25), t(40)), (t(25), t(40)), (t(55), t(90))];
    let s = split(&marks, &sleeps, t(0), t(60));
    assert_eq!((s.works, s.checks, s.asleep), (m(25), m(15), m(20)));
    assert_eq!(whole(&s) + s.asleep, m(60));
}

#[test]
fn edges_are_clamped() {
    assert_eq!(split(&[], &[], t(0), t(9)).works, m(9));
    let s = split(&[mark(-20, Phase::Human), mark(99, Phase::Silent)], &[], t(0), t(10));
    assert_eq!((s.human, whole(&s)), (m(10), m(10)));
    let none = split(&[mark(0, Phase::Works)], &[], t(5), t(5));
    assert_eq!((whole(&none), none.most()), (m(0), None));
}

#[test]
fn a_done_task_names_what_took_most_only_when_it_ran_long() {
    let s = split(&[mark(0, Phase::Works), mark(10, Phase::Checks)], &[(t(36), t(46))], t(0), t(46));
    assert_eq!(
        words::went(m(36), Some(&s)),
        " · больше всего ушло на проверки: 26 мин · сон компьютера 10 мин не в счёт"
    );
    assert_eq!(words::went(m(30), Some(&s)), " · сон компьютера 10 мин не в счёт");
    // Очередь ничего не отмечала — придумывать нечего.
    assert_eq!(words::went(m(90), None), "");
}

#[test]
fn status_says_how_long_what_now_and_when_the_agent_wrote() {
    let live = |quiet: i64, doing| {
        let base = words::Live {
            time: m(42),
            asleep: m(0),
            phase: Some(Phase::Works),
            quiet: Some(m(quiet)),
            handed: false,
            ended: false,
            running: true,
            reviewing: false,
            doing,
        };
        words::live(&base)
    };
    assert_eq!(live(2, "cargo test"), "идёт 42 мин · агент работает: cargo test · писал в журнал 2 мин назад");
    assert_eq!(live(4, ""), "идёт 42 мин · агент думает · писал в журнал 4 мин назад");
    assert_eq!(live(7, "cargo test"), "идёт 42 мин · молчит 7 мин · писал в журнал 7 мин назад");
    // Ждущую проверку безопасности не называют молчанием.
    let waits = words::Live {
        time: m(42),
        asleep: m(0),
        phase: Some(Phase::Checks),
        quiet: Some(m(31)),
        handed: true,
        ended: true,
        running: true,
        reviewing: true,
        doing: "",
    };
    assert_eq!(words::live(&waits), "идёт 42 мин · жду проверку безопасности · писал в журнал 31 мин назад");
    // Сданный и законченный ход не молчит, ведёт очередь кто-нибудь или нет.
    for (handed, ended, running) in
        [(true, true, false), (true, false, false), (false, true, false), (false, true, true)]
    {
        let over = words::Live { quiet: Some(m(120)), handed, ended, running, reviewing: false, phase: None, ..waits };
        assert_eq!(
            words::live(&over),
            "идёт 42 мин · сессия закончила ход · писал в журнал 2 ч 0 мин назад",
            "{handed} {ended} {running}"
        );
    }
}

#[test]
fn time_without_anyone_leading_the_queue_is_not_work() {
    let mut marks = vec![mark(10, Phase::Checks)];
    assert!(left(&mut marks, t(15)));
    let s = split(&marks, &[], t(0), t(4000));
    assert_eq!((s.works, s.checks, s.closed), (m(10), m(5), m(3985)));
    // Человека ждут и без ведущего; у задачи без отметок их и не появляется.
    assert!(!left(&mut vec![mark(10, Phase::Human)], t(15)) && !left(&mut Vec::new(), t(15)));
}
