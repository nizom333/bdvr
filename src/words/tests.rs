use super::*;
use crate::board::{Delay, Reason as Delayed, Sum, Total};
use crate::engine::{Why, Words};
use crate::finish::Flaw;
use crate::journal::{Paid, Spend};
use crate::study::{Part, Study};
use jiff::SignedDuration;

#[test]
fn failure_from_before_the_epic_is_not_fixed_inside_it() {
    let text = whole(".bdv/final", 1, "/tmp/final.log");
    assert!(text.contains("`.bdv/final` на общей ветке"), "{text}");
    assert!(text.contains("на ветке, от которой начата общая"), "{text}");
    assert!(text.contains("`QUESTION:`"), "{text}");
}

#[test]
fn a_shared_file_is_named_in_status_and_only_its_task_in_the_list() {
    let why = Delayed::File { with: "shop-1".into(), path: "src/x.rs".into() };
    assert_eq!(delayed_task(&why), "общий файл с shop-1");
    let held = Delay { why, tasks: vec!["shop-2".into()] };
    assert_eq!(delay(&held), "ждёт shop-2: общий файл с shop-1 — src/x.rs");
    // Так запись лежит на доске и в `status --json`.
    let json = serde_json::json!({"kind": "file", "with": "shop-1", "path": "src/x.rs", "tasks": ["shop-2"]});
    assert_eq!(serde_json::to_value(&held).unwrap(), json);
    assert_eq!(serde_json::from_value::<Delay>(json).unwrap(), held);
}

#[test]
fn tokens_of_a_task_are_told_with_the_new_ones_apart() {
    let s = Spend { input: 2_000, output: 30_000, written: 180_000, read: 2_100_000, ..Spend::default() };
    assert_eq!(volume(&s), "новое 182 тыс. · ответ 30 тыс. · из кеша 2,1 млн", "старая запись — без цен");
    let paid = Paid { new: 520_000, output: 300_000, read: 200_000, again: 260_000 };
    let s = Spend { again: 103_000, paid, ..s };
    assert_eq!(
        volume(&s),
        "новое 182 тыс. ($0.52), из них 103 тыс. ($0.26) заново: кеш остыл · ответ 30 тыс. ($0.30) · из кеша 2,1 млн ($0.20)"
    );
    assert_eq!(parts(&s), "вход 2 тыс., ответ 30 тыс., запись в кеш 180 тыс., чтение кеша 2,1 млн");
}

#[test]
fn done_task_is_told_by_time_and_tokens_first() {
    let spend =
        Spend { input: 2_000, written: 110_000, output: 28_000, read: 1_300_000, micros: 680_000, ..Spend::default() };
    let sum = Sum { spend, requests: 17, ..Sum::default() };
    let twelve = Some(SignedDuration::from_mins(12));
    assert_eq!(
        done(twelve, &sum),
        "сделана за 12 мин · 1,4 млн токенов: новое 112 тыс., ответ 28 тыс., из кеша 1,3 млн · запросов 17 · по прайсу API $0,68"
    );
    let both = Sum { looked: 210_000, returned: 90_000, ..sum.clone() };
    let line = done(twelve, &both);
    assert!(line.contains("из кеша 1,3 млн · из них ревью 210 тыс., возвраты 90 тыс. · "), "{line}");
    let unknown = Sum { spend: Spend { micros: 680_000, ..Spend::default() }, ..Sum::default() };
    assert_eq!(done(None, &unknown), "сделана · по прайсу API $0,68", "без журнала нулей не пишем");
    assert!(summary("a", twelve, &sum).starts_with("a: 12 мин · 1,4 млн токенов: "));
    let row = row("a", twelve, true, &sum, "opus");
    let cells: Vec<_> = row.split("  ").map(str::trim).filter(|c| !c.is_empty()).collect();
    assert_eq!(cells, ["a", "12 мин, идёт", "1,4 млн", "17", "opus", "$0,68"]);
}

#[test]
fn a_model_without_a_price_is_told_in_tokens_only() {
    let s = Spend { input: 10, read: 2_000, ..Spend::default() };
    assert_eq!(crate::price::micros("glm-4.6", &s), 0);
    assert!(crate::price::micros("claude-opus-9", &s) > 0, "семейство известно — цена есть");
    let sum = Sum { spend: s, requests: 1, ..Sum::default() };
    for said in [amount(&s), summary("a", None, &sum), done(None, &sum)] {
        assert!(said.contains("2 тыс.") && !said.contains('$'), "{said}");
    }
    assert!(row("a", None, false, &sum, "glm-4.6").ends_with('—'));
    let bound = crate::bench::bound(1, 1, 1, "glm-4.6");
    assert_eq!(bound, crate::bench::bound(1, 1, 1, "claude-sonnet-5-5"));
}

#[test]
fn shares_of_a_session_are_in_tokens() {
    let spend = Spend { read: 2_000_000, micros: 1_000_000, ..Spend::default() };
    let part = |requests, micros, tokens| Part { requests, micros, tokens };
    let study = Study {
        all: part(4, 1_000_000, 2_000_000),
        reading: Some(part(1, 600_000, 500_000)),
        after: part(1, 100_000, 200_000),
        ..Study::default()
    };
    let lines = self::study(&Total { spend, study, ..Total::default() }).join("\n");
    assert!(lines.contains("до первой правки: запросов 1, 500 тыс. токенов, 25% ($0,60)"), "{lines}");
    assert!(lines.contains("после READY, без просьбы очереди: запросов 1, 200 тыс. токенов, 10% ($0,10)"), "{lines}");
}

#[test]
fn crashed_check_is_told_apart_from_failed_tests() {
    let crashed = Flaw::Check { code: Some(137), tail: "Killed".into(), minutes: 20, both: String::new() };
    assert!(!crashed.for_agent());
    assert!(flaw(&crashed).contains("нехватки памяти"), "{}", flaw(&crashed));
    assert!(Flaw::Check { code: Some(1), tail: String::new(), minutes: 20, both: String::new() }.for_agent());
}

#[test]
fn consent_is_confirmed_in_words() {
    let check = |flaw| retried(&Why::Check { flaw, repeated: false });
    assert!(check(Flaw::TestsCut { tests: vec![], free: true }).contains("согласие принято"));
    assert!(!check(Flaw::CheckChanged).contains("согласие"));
    assert!(retried(&Why::Silent).contains("вернётся"));
}

#[test]
fn words_to_a_session_are_one_line() {
    for words in [Words::GoOn, Words::Halted, Words::Hint, Words::Answer("синий,\n\u{1b} как в макете".into())]
    {
        let text = wake("shop-1", &words);
        assert!(text.contains("`shop-1`") && !text.contains(char::is_control), "{text}");
    }
    assert!(wake("a", &Words::Answer("синий,\nда".into())).contains("синий, да —"));
}
