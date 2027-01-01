//! Предложения ослабить или усилить правило: по доске, без Claude.

use std::path::Path;

use bdvr::advice::{self, Advice, Turn};
use bdvr::board::Board;
use bdvr::engine::{Parked, Why, Words};
use bdvr::finish::Flaw;
use bdvr::kinds::{Before, Kind, Own, Rule, Rules, Sign};
use bdvr::model::Issue;
use bdvr::whatif;
use bdvr::words;
use jiff::{SignedDuration, Timestamp};
use serde_json::json;
use tempfile::TempDir;

const NONE: Rule = Rule { code: false, check: false, accept: false, merge: false, answer: None };
const CODE: Rule = Rule { code: true, ..NONE };
const MERGE: Rule = Rule { merge: true, ..NONE };

/// Доска и задачи трекера: каждая следующая задача позже прежней.
struct Past {
    _dir: TempDir,
    board: Board,
    issues: Vec<Issue>,
}

impl Past {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let board = Board::open(dir.path(), Path::new("/p/shop")).unwrap();
        Self { _dir: dir, board, issues: Vec::new() }
    }

    /// Задача с метками встала перед слиянием и влита; `remark` — человек вернул её с замечанием.
    fn task(&mut self, labels: &[&str], remark: bool) {
        self.add(labels, "task", true, remark);
    }

    fn add(&mut self, labels: &[&str], kind: &str, held: bool, remark: bool) {
        let n = self.issues.len();
        let id = format!("t{n}");
        let issue = json!({"id": id, "title": id, "status": "closed", "labels": labels, "issue_type": kind});
        self.issues.push(serde_json::from_value(issue).unwrap());
        let start: Timestamp = "2026-12-01T00:00:00Z".parse().unwrap();
        let say = |minute: usize, text: &str| {
            let at = start + SignedDuration::from_mins((n * 10 + minute) as i64);
            self.board.tell(at, Some(&id), text).unwrap();
        };
        say(0, "сессия запущена");
        if held {
            let flaw = Flaw::Held { mark: "c".into(), before: Before::Merge };
            let why = Why::Check { flaw, repeated: false };
            let parked = Parked { issue: id.clone(), session: None, since: start, why, words: Words::GoOn };
            say(1, &words::parked(&parked));
        }
        if remark {
            say(2, words::ANSWERED);
        }
        say(3, &format!("{} за 1 мин", words::DONE));
    }

    fn advise(&self, mine: &Rules, project: &Rules, always: bool) -> Vec<Advice> {
        let history = whatif::history(&self.board, &self.issues).unwrap();
        advice::advise(&history, mine, project, always, &advice::kept(&self.board).unwrap())
    }
}

fn rules(named: &[(Kind, Rule)]) -> Rules {
    let mut rules = Rules::default();
    named.iter().for_each(|(kind, rule)| rules.set(*kind, *rule));
    rules
}

/// Что предложено: вид, в какую сторону, каким станет правило.
fn offered(all: &[Advice]) -> Vec<(&str, Turn, Rule)> {
    all.iter().map(|a| (a.subject.name.as_str(), a.turn, a.to)).collect()
}

const SIMPLE: &[&str] = &["complexity:simple"];

fn accepted(count: usize) -> Past {
    let mut past = Past::new();
    (0..count).for_each(|_| past.task(SIMPLE, false));
    past
}

#[test]
fn a_long_row_without_remarks_releases_the_kind() {
    let mine = rules(&[(Kind::Simple, MERGE)]);
    let all = accepted(10).advise(&mine, &Rules::default(), false);
    assert_eq!(offered(&all), [("stops.simple", Turn::Loosen, NONE)]);
    assert_eq!(all[0].apply(&mine).get(Kind::Simple), Some(NONE));
    assert_eq!(
        words::advice(&all[0]),
        "«Простые»: подряд принято без правок задач: 10. Можно отпустить: не ждать вас перед слиянием."
    );
}

#[test]
fn little_history_and_a_broken_row_say_nothing() {
    let mine = rules(&[(Kind::Simple, MERGE)]);
    assert_eq!(Past::new().advise(&mine, &Rules::default(), false), []);
    let mut past = accepted(9);
    assert_eq!(past.advise(&mine, &Rules::default(), false), []);
    past.task(SIMPLE, true);
    (0..9).for_each(|_| past.task(SIMPLE, false));
    assert_eq!(past.advise(&mine, &Rules::default(), false), []);
}

#[test]
fn only_the_persons_own_stop_can_be_released() {
    let past = accepted(10);
    let simple = rules(&[(Kind::Simple, MERGE)]);
    // Остановку держит файл проекта, «всегда» или её нет вовсе: снимать человеку нечего.
    assert_eq!(past.advise(&simple, &simple, false), []);
    assert_eq!(past.advise(&simple, &Rules::default(), true), []);
    assert_eq!(past.advise(&Rules::default(), &Rules::default(), false), []);
}

#[test]
fn a_task_with_its_own_mode_says_nothing_about_the_kind() {
    let mut past = Past::new();
    (0..10).for_each(|_| past.task(&["complexity:simple", "stop:merge"], false));
    assert_eq!(past.advise(&rules(&[(Kind::Simple, MERGE)]), &Rules::default(), false), []);
}

#[test]
fn risky_kinds_are_never_released() {
    let mut money = Past::new();
    (0..10).for_each(|_| money.task(&["complexity:simple", "risk:high"], false));
    let mine = rules(&[(Kind::Money, MERGE)]);
    assert_eq!(money.advise(&mine, &Rules::default(), false), []);
    // И заодно с простыми, пока своей остановки у денег нет.
    let simple = rules(&[(Kind::Simple, MERGE)]);
    assert_eq!(money.advise(&simple, &Rules::default(), false), []);
    // Деньги держит их правило: простые отпускать можно.
    let both = rules(&[(Kind::Simple, MERGE), (Kind::Money, MERGE)]);
    let all = money.advise(&both, &Rules::default(), false);
    assert_eq!(offered(&all), [("stops.simple", Turn::Loosen, NONE)]);
}

#[test]
fn frequent_fixes_call_earlier() {
    let mut past = Past::new();
    for n in 0..5 {
        past.add(&[], "bug", false, false);
        assert_eq!(past.advise(&Rules::default(), &Rules::default(), false), [], "{n}");
    }
    let mut past = Past::new();
    (0..2).for_each(|_| past.task(SIMPLE, false));
    (0..3).for_each(|_| past.task(SIMPLE, true));
    let all = past.advise(&Rules::default(), &Rules::default(), false);
    assert_eq!(offered(&all), [("stops.simple", Turn::Tighten, MERGE)]);
    assert_eq!(
        words::advice(&all[0]),
        "«Простые»: из последних 5 задач вы потом правили 3. Лучше звать раньше: ждать вас перед слиянием."
    );
    // Готовое уже показывают, а правки идут — звать с планом.
    let all = past.advise(&rules(&[(Kind::Simple, MERGE)]), &Rules::default(), false);
    assert_eq!(offered(&all), [("stops.simple", Turn::Tighten, Rule { code: true, ..MERGE })]);
    assert_eq!(past.advise(&rules(&[(Kind::Simple, CODE)]), &Rules::default(), false), []);
}

#[test]
fn a_declined_advice_returns_only_after_a_notable_change() {
    let mine = rules(&[(Kind::Simple, MERGE)]);
    let mut past = accepted(10);
    let all = past.advise(&mine, &Rules::default(), false);
    advice::keep(&past.board, &all[0]).unwrap();
    assert_eq!(past.advise(&mine, &Rules::default(), false), []);
    (0..4).for_each(|_| past.task(SIMPLE, false));
    assert_eq!(past.advise(&mine, &Rules::default(), false), []);
    past.task(SIMPLE, false);
    let all = past.advise(&mine, &Rules::default(), false);
    assert_eq!(all[0].count, 15);
    advice::keep(&past.board, &all[0]).unwrap();
    assert_eq!(past.advise(&mine, &Rules::default(), false), []);
}

#[test]
fn an_own_kind_is_advised_by_its_sign() {
    let own = Own { name: "тексты".into(), sign: Sign::Label("text".into()), rule: MERGE };
    let mut mine = Rules::default();
    mine.own.push(own);
    let mut past = Past::new();
    (0..10).for_each(|_| past.task(&["text"], false));
    let all = past.advise(&mine, &Rules::default(), false);
    assert_eq!(offered(&all), [("тексты", Turn::Loosen, NONE)]);
    assert_eq!(all[0].apply(&mine).own[0].rule, NONE);
}

#[test]
fn an_advice_about_answers_alone_says_so() {
    let rule = |answer| json!({"code": false, "check": false, "accept": false, "merge": false, "answer": answer});
    let one: Advice = serde_json::from_value(json!({
        "subject": {"name": "stops.simple", "sign": null},
        "turn": "loosen", "from": rule("30"), "to": rule("now"), "count": 12, "of": 12,
    }))
    .unwrap();
    assert_eq!(
        words::advice(&one),
        "«Простые»: подряд принято без правок задач: 12. Можно отпустить: не ждать ответа на вопросы."
    );
}
