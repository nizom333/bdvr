//! Журнал сессии: дочитывание, счёт токенов и чужие записи.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use bdvr::board::{Board, Total};
use bdvr::engine::Words;
use bdvr::finish::Flaw;
use bdvr::journal::{Advisor, Call, Halt, HaltKind, Journal, Paid, Spend};
use bdvr::kinds::Kind;
use bdvr::stop::{self, Mark};
use bdvr::study::{Cause, Output, Part, Purpose, Spent, Tool};
use bdvr::words;
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;

const ID: &str = "a1b2c3d4-0000-4000-8000-000000000000";

fn add(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    OpenOptions::new().create(true).append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

fn says(sec: u32, id: &str, part: &Value, output: u64) -> String {
    let usage = json!({"input_tokens": 1, "output_tokens": output, "cache_creation_input_tokens": 100, "cache_read_input_tokens": 1000,
        "cache_creation": {"ephemeral_1h_input_tokens": 60, "ephemeral_5m_input_tokens": 40}});
    let message = json!({"id": id, "model": "claude-sonnet-5-5", "content": [part], "usage": usage});
    json!({"type": "assistant", "timestamp": format!("2026-12-20T00:00:{sec:02}Z"), "message": message}).to_string()
        + "\n"
}

fn result(sec: u32, call: &str, failed: bool) -> String {
    let part = json!({"type": "tool_result", "tool_use_id": call, "is_error": failed, "content": "…"});
    json!({"type": "user", "timestamp": format!("2026-12-20T00:00:{sec:02}Z"), "message": {"content": [part]}})
        .to_string()
        + "\n"
}

fn file(dir: &TempDir, project: &str) -> PathBuf {
    dir.path().join("projects").join(project).join(format!("{ID}.jsonl"))
}

#[test]
fn reads_on_from_where_it_stopped() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    assert!(j.steps().is_empty(), "журнала ещё нет");

    add(&path, &says(1, "m1", &json!({"type": "text", "text": "Смотрю код"}), 3));
    let call = says(
        2,
        "m1",
        &json!({"type": "tool_use", "id": "c1", "name": "Bash", "input": {"command": "ls", "description": "Список файлов"}}),
        9,
    );
    let (head, tail) = call.split_at(40);
    add(&path, head);
    j.read(dir.path(), ID);
    assert_eq!((j.steps().len(), j.calls().len()), (1, 0), "недописанная строка ждёт");
    add(&path, tail);
    j.read(dir.path(), ID);
    assert_eq!((j.doing(), j.calls()), ("Список файлов", &[Call::Running][..]));
    add(&path, &result(5, "c1", true));
    add(&path, "мусор\n{\"type\":\"new-kind\"}\n");
    add(&path, "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n");
    j.read(dir.path(), ID);
    assert_eq!((j.doing(), j.calls(), j.failed(), j.compactions()), ("", &[Call::Failed][..], 1, 1));
    // Один ответ в двух строках — один расход, выход берётся больший.
    let s = j.spend();
    assert_eq!(
        Spend { again: 0, paid: Paid::default(), ..s },
        Spend { input: 1, output: 9, written: 100, hour: 60, read: 1000, micros: 532, ..Spend::default() }
    );
    assert_eq!(s.paid, Paid { new: 342, output: 90, read: 100, again: 0 });
    assert_eq!(j.model(), "claude-sonnet-5-5");
}

#[test]
fn counts_subagents_and_other_folders() {
    let dir = TempDir::new().unwrap();
    add(&file(&dir, "p"), &says(1, "m1", &json!({"type": "text", "text": "Начал"}), 1));
    add(&file(&dir, "p-worktree"), &says(3, "m2", &json!({"type": "text", "text": "Готово"}), 1));
    let helper = dir.path().join("projects/p").join(ID).join("subagents/agent-1.jsonl");
    add(&helper, &says(2, "m3", &json!({"type": "text", "text": "Слова помощника"}), 1));
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    assert_eq!(j.spend().output, 3);
    assert_eq!(j.steps().iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Начал", "Готово"]);
}

/// Записи настоящих отказов Claude Code 2.1.353.
#[test]
fn sees_the_failure_that_cut_the_turn() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let cut = |sec: u32, error: &str, text: &str| {
        let message =
            json!({"id": format!("e{sec}"), "model": "<synthetic>", "content": [{"type": "text", "text": text}]});
        json!({"type": "assistant", "timestamp": format!("2026-12-20T00:00:{sec:02}Z"), "isApiErrorMessage": true,
               "error": error, "message": message})
        .to_string()
            + "\n{\"type\":\"system\",\"subtype\":\"turn_duration\",\"timestamp\":\"2026-12-20T00:00:59Z\"}\n"
    };
    let mut j = Journal::default();
    let mut halt = |text: &str| {
        add(&path, text);
        j.read(dir.path(), ID);
        j.pulse().unwrap().halt
    };
    let at = |sec: u32| format!("2026-12-20T00:00:{sec:02}Z").parse().unwrap();
    assert_eq!(halt(&says(1, "m1", &json!({"type": "text", "text": "Работаю"}), 1)), None);
    let weekly = "You've hit your weekly limit · resets 11am (Asia/Tashkent) · out of usage credits";
    let until = Some("2026-12-20T06:00:00Z".parse().unwrap());
    assert_eq!(
        halt(&cut(2, "rate_limit", weekly)),
        Some(Halt { kind: HaltKind::Limit, at: at(2), until, said: weekly.into() })
    );
    assert_eq!(halt(&result(3, "c1", false)), None, "ход пошёл дальше");
    let slept = "API Error: Your computer went to sleep mid-response. The response above may be incomplete.";
    assert_eq!(halt(&cut(4, "server_error", slept)).unwrap().kind, HaltKind::Server);
    assert_eq!(halt(&cut(5, "unknown", "Request timed out")).unwrap().kind, HaltKind::Server);
    for kind in ["max_output_tokens", "invalid_request", "ещё неизвестный"] {
        assert_eq!(halt(&cut(5, kind, "")).unwrap().kind, HaltKind::Server, "{kind}: остальным задачам не мешает");
    }
    assert_eq!(halt(&cut(6, "authentication_failed", "Please run /login")).unwrap().kind, HaltKind::Access);
}

/// Claude Code 2.1.353 пишет `turn_duration`, когда ход кончился; следующая запись хода его отменяет.
#[test]
fn sees_that_the_turn_ended() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let mut j = Journal::default();
    let mut ended = |line: &str| {
        add(&path, line);
        j.read(dir.path(), ID);
        j.pulse().unwrap().ended
    };
    assert!(!ended(&says(1, "m1", &json!({"type": "text", "text": "Готово\nREADY"}), 1)));
    assert!(ended("{\"type\":\"system\",\"subtype\":\"turn_duration\",\"timestamp\":\"2026-12-20T00:00:02Z\"}\n"));
    assert!(!ended(&says(3, "m2", &json!({"type": "text", "text": "Ещё"}), 1)), "ход пошёл дальше");
}

#[test]
fn ready_is_the_last_word_of_the_session_itself() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let mut j = Journal::default();
    let mut ready = |line: &str| {
        add(&path, line);
        j.read(dir.path(), ID);
        j.pulse().unwrap().ready
    };
    let text = |sec, id, text: &str| says(sec, id, &json!({"type": "text", "text": text}), 1);
    assert!(!ready(&text(1, "m1", "READY — так закончу отчёт")));
    assert!(ready(&text(2, "m2", "Сделал.\n\n**READY**\n")));
    let helper = dir.path().join("projects/p").join(ID).join("subagents/agent-1.jsonl");
    add(&helper, &text(3, "m3", "READY"));
    let asked = json!({"type": "user", "timestamp": "2026-12-20T00:00:04Z", "message": {"content": "Исправь"}});
    assert!(!ready(&format!("{asked}\n")), "сказано новое — работа снова идёт, а помощник не в счёт");
    assert!(ready(&text(5, "m4", "Исправил.\nREADY")));
    assert!(!ready(&says(6, "m5", &json!({"type": "tool_use", "id": "c1", "name": "Bash", "input": {}}), 1)));
    assert!(!ready(&result(7, "c1", false)));
}

/// Проверка безопасности будит сессию уже после отчёта, и READY в ответе ей часто забывают.
#[test]
fn an_answer_to_a_notice_does_not_undo_the_report() {
    let text = |sec, id, text: &str| says(sec, id, &json!({"type": "text", "text": text}), 1);
    let call = says(4, "m3", &json!({"type": "tool_use", "id": "c1", "name": "Bash", "input": {}}), 1);
    let said = |text: &str| {
        let r = json!({"type": "user", "timestamp": "2026-12-20T00:00:02Z", "message": {"content": text}});
        format!("{r}\n")
    };
    let notice = said("<task-notification>дыра</task-notification>");
    let done = text(1, "m1", "Сделал.\nREADY");
    let seen = text(3, "m2", "Так велела задача.");
    let error = seen.replacen('{', r#"{"isApiErrorMessage":true,"#, 1);
    let read = |lines: &[&str]| {
        let dir = TempDir::new().unwrap();
        add(&file(&dir, "p"), &lines.concat());
        let mut j = Journal::default();
        j.read(dir.path(), ID);
        (j.pulse().unwrap().ready, j.report())
    };
    assert_eq!(read(&[&done, &notice, &notice, &seen]), (true, "Сделал.\n\nТак велела задача.".into()));
    assert!(!read(&[&done, &notice]).0, "ещё не ответила");
    assert!(!read(&[&done, &notice, &error]).0, "отказ API — не ответ");
    assert!(!read(&[&done, &notice, &seen, &call, &seen]).0, "взялась исправлять — сдаёт заново");
    assert!(!read(&[&done, &said("Исправь"), &seen]).0);
    assert!(!read(&[&seen, &notice, &seen]).0, "и до уведомления не было готово");
    let fixed = text(5, "m4", "Исправил.\nREADY");
    assert_eq!(read(&[&done, &notice, &seen, &call, &fixed]), (true, "Исправил.".into()));
}

#[test]
fn shows_where_the_requests_went() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let request = |n: u32, written: u64, read: u64, part: Value| {
        let usage = json!({"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": written,
            "cache_read_input_tokens": read});
        let message = json!({"id": format!("m{n}"), "model": "claude-sonnet-5-5", "content": [part], "usage": usage});
        json!({"type": "assistant", "timestamp": format!("2026-12-20T00:00:{n:02}Z"), "message": message}).to_string()
            + "\n"
    };
    let bash =
        |id: &str, command: &str| json!({"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}});
    let output = |id: &str, text: &str| {
        let part = json!({"type": "tool_result", "tool_use_id": id, "content": [{"type": "text", "text": text}]});
        json!({"type": "user", "timestamp": "2026-12-20T00:00:30Z", "message": {"content": [part]}}).to_string() + "\n"
    };
    let said = |text: &str| {
        json!({"type": "user", "timestamp": "2026-12-20T00:00:31Z", "message": {"content": text}}).to_string() + "\n"
    };
    let text = |text: &str| json!({"type": "text", "text": text});
    for line in [
        request(1, 20_000, 0, bash("c1", "cd /p/shop && cat big.php\necho")),
        request(1, 20_000, 0, text("Одна запись в двух строках")),
        output("c1", &"я".repeat(5000)),
        request(2, 10_000, 20_000, bash("c2", "cat > a.php <<EOF")),
        output("c2", ""),
        // Кеш остыл: всё записано заново.
        request(3, 31_000, 0, text("Сделал.\nREADY")),
        said("<task-notification>проверка</task-notification>"),
        request(4, 1_000, 31_000, text("Видел.\nREADY")),
        said("The work on the task is not merged yet."),
        "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n".to_owned(),
        request(5, 9_000, 10_000, text("Исправил.\nREADY")),
    ] {
        add(&path, &line);
    }
    let helper = dir.path().join("projects/p").join(ID).join("subagents/agent-1.jsonl");
    add(&helper, &request(9, 1_000, 0, text("Помог")));
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let s = j.study();
    assert_eq!((s.all.requests, s.helpers.requests), (5, 1));
    assert_eq!(
        s.reading,
        Some(Part { requests: 1, micros: 50_000, tokens: 20_000 }),
        "первая правка — во втором запросе"
    );
    assert_eq!(s.returned, 19_000, "исправление после уведомления и просьбы очереди — возврат");
    assert_eq!(s.after.requests, 1, "ответ на уведомление никому не нужен, а исправление просила очередь");
    assert_eq!((s.misses, s.missed), (1, 30_000), "после сжатия чтение падает законно");
    assert_eq!((s.first, s.peak, s.compacted), (20_000, 32_000, vec![4]));
    assert_eq!(j.pulse().unwrap().context, 19_000, "последний запрос самой сессии, а не самый большой");
    add(&path, "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n");
    j.read(dir.path(), ID);
    assert_eq!(j.pulse().unwrap().context, 0, "после сжатия прежний размер ничего не значит");
    assert_eq!(s.tools["Bash"], Tool { calls: 2, failed: 0 });
    assert_eq!(s.biggest[0], Output { what: "cat big.php".into(), chars: 5000, request: 1 });
    // Запись Sonnet 5.5 — $2.50 за миллион.
    let spend = j.spend();
    assert_eq!((spend.again, spend.paid.again), (30_000, 75_000), "остывший кеш оплачен заново");
    assert_eq!(spend.micros, spend.paid.new + spend.paid.output + spend.paid.read);

    let last: jiff::Timestamp = "2026-12-20T00:00:31Z".parse().unwrap();
    assert_eq!(j.wake(last + jiff::SignedDuration::from_mins(4)), None, "кеш ещё тёплый");
    let cold = j.wake(last + jiff::SignedDuration::from_mins(6));
    assert_eq!(cold, Some(47_500), "весь контекст последнего запроса — записью заново");
}

#[test]
fn words_of_the_program_itself_are_not_requests() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let line = |n: u32, model: &str, written: u64, read: u64| {
        let usage = json!({"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": written,
            "cache_read_input_tokens": read});
        let message = json!({"id": format!("m{n}"), "model": model, "content": [{"type": "text", "text": "…"}],
            "usage": usage});
        json!({"type": "assistant", "timestamp": format!("2026-12-20T00:00:{n:02}Z"), "message": message}).to_string()
            + "\n"
    };
    // Такие записи с нулями в журналах ai-getaway: «No response requested.», ошибки API, лимит.
    for l in [
        line(1, "claude-sonnet-5-5", 20_000, 0),
        line(2, "<synthetic>", 0, 0),
        line(3, "claude-sonnet-5-5", 1_000, 20_000),
    ] {
        add(&path, &l);
    }
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let s = j.study();
    assert_eq!((s.all.requests, s.misses), (2, 0));
}

#[test]
fn keys_from_commands_are_not_kept() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let commands = [
        ("TOKEN=s3cret curl -H 'Authorization: s3cret' https://x", "curl"),
        ("cd /p && /usr/bin/mysql -ps3cret shop", "mysql"),
        ("sed -n '1,9p' a.php; curl -u me:s3cret https://x", "sed -n '1,9p' a.php"),
    ];
    for (n, (command, _)) in commands.iter().enumerate() {
        let part = json!({"type": "tool_use", "id": format!("c{n}"), "name": "Bash", "input": {"command": command}});
        let usage = json!({"input_tokens": 1, "output_tokens": 1});
        let message = json!({"id": format!("m{n}"), "model": "claude-sonnet-5-5", "content": [part], "usage": usage});
        add(
            &path,
            &(json!({"type": "assistant", "timestamp": "2026-12-20T00:00:01Z", "message": message}).to_string() + "\n"),
        );
        let result = json!({"type": "tool_result", "tool_use_id": format!("c{n}"), "content": "я".repeat(9 - n)});
        add(
            &path,
            &(json!({"type": "user", "timestamp": "2026-12-20T00:00:02Z", "message": {"content": [result]}})
                .to_string()
                + "\n"),
        );
    }
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let kept: Vec<_> = j.study().biggest.into_iter().map(|o| o.what).collect();
    assert_eq!(kept, commands.map(|(_, what)| what));
}

/// Строка `первая правка` из разбора сессии; вызовы сгруппированы по запросам модели.
fn first_edit(requests: &[&[(&str, &str)]]) -> Option<String> {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    for (n, calls) in requests.iter().enumerate() {
        for (i, (tool, arg)) in calls.iter().enumerate() {
            let input = if *tool == "Bash" { json!({"command": arg}) } else { json!({"file_path": arg}) };
            let part = json!({"type": "tool_use", "id": format!("c{n}-{i}"), "name": tool, "input": input});
            // Claude Code пишет каждый вызов отдельной строкой с одним id запроса и папкой сессии.
            let line = says(1, &format!("m{n}"), &part, 1);
            add(&path, &line.replacen('{', "{\"cwd\":\"/work/test/shop\",", 1));
        }
    }
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let lines = words::study(&Total::from(&j));
    lines.into_iter().find_map(|l| l.strip_prefix("первая правка: ").map(str::to_owned))
}

#[test]
fn names_what_the_session_edited_first() {
    let cat_test = "cat > tests/Feature/Orders/CartTest.php <<'EOF'\n<?php require 'app/Cart.php';\nEOF";
    let sed_code = "sed -i '' 's/a/b/' app/Models/Order.php";
    for (requests, expected) in [
        (vec![vec![("Edit", "/work/test/shop/tests/work.rs")]], Some("тест")),
        (vec![vec![("Write", "/work/test/shop/src/work.rs")]], Some("код")),
        (vec![vec![("Bash", cat_test)]], Some("тест")),
        (vec![vec![("Bash", sed_code)]], Some("код")),
        (vec![vec![("Bash", "sed -i 's/a/b/' tests/x_test.py app/x.py")]], Some("тест и код одним запросом")),
        (vec![vec![("Write", "tests/x_test.py"), ("Edit", "app/x.py")]], Some("тест и код одним запросом")),
        // Решает первый запрос с правкой, а не следующие.
        (vec![vec![("Bash", sed_code)], vec![("Bash", cat_test)]], Some("код")),
        (vec![vec![("Bash", "cat tests/a_test.sh")], vec![("Bash", sed_code)]], Some("код")),
        (vec![vec![("Bash", "grep -n x tests/"), ("Bash", sed_code)]], Some("код")),
        // Временный файл и папка самой сессии в пути не в счёт.
        (vec![vec![("Bash", "cd /work/test/shop && cat > src/a.rs <<EOF\nx\nEOF\necho ok > /tmp/a.log")]], Some("код")),
        (vec![vec![("Bash", "cat <<< x > tests/a.sh\nsed -i s/a/b/ src/a.rs")]], Some("тест и код одним запросом")),
        (vec![vec![("Bash", "cat > tests/a.sh <<EOF\nx\nEOF\nmake > \"${TMPDIR:-/tmp}/a.log\"")]], Some("тест")),
        (vec![vec![("Bash", "cat tests/a_test.sh")], vec![("Read", "src/a.rs")]], None),
    ] {
        assert_eq!(
            first_edit(&requests.iter().map(Vec::as_slice).collect::<Vec<_>>()).as_deref(),
            expected,
            "{requests:?}"
        );
    }
}

#[test]
fn advisor_tokens_are_taken_from_iterations_and_priced_as_its_model() {
    let dir = TempDir::new().unwrap();
    // Как в журнале Claude Code 2.1.353: верхний usage токенов советника не содержит.
    let advised = json!({"type": "advisor_message", "model": "claude-opus-5-5", "input_tokens": 87_625,
        "output_tokens": 8_415, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0});
    let own = json!({"type": "message", "input_tokens": 2, "output_tokens": 103});
    let usage = json!({"input_tokens": 4, "output_tokens": 834, "iterations": [own, advised, own]});
    let message = json!({"id": "m", "model": "claude-sonnet-5-5", "content": [], "usage": usage});
    let line = json!({"type": "assistant", "timestamp": "2026-12-20T00:00:00Z", "message": message}).to_string() + "\n";
    // Ответ записан двумя строками с одним расходом: считается раз.
    add(&file(&dir, "p"), &line.repeat(2));
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let s = j.spend();
    assert_eq!(s.advisor, Advisor { calls: 1, input: 87_625, output: 8_415, micros: 518_800, answer_micros: 168_300 });
    // Sonnet 5.5: 4 × $2 + 834 × $10; Opus 5.5: 87 625 × $4 + 8 415 × $20 (за миллион).
    assert_eq!(s.micros, 8 + 8_340 + 518_800);
    assert_eq!((s.input, s.output), (4, 834), "контекст самой сессии без советника");
    assert_eq!(s.tokens(), 4 + 834 + 87_625 + 8_415);
    assert_eq!(s.paid.new + s.paid.output + s.paid.read, s.micros);
    let total = Total::from(&j);
    let said = words::study(&total).join("\n");
    assert!(said.contains("советник: 1 вызов, вход 88 тыс., ответ 8 тыс."), "{said}");
}

#[test]
fn a_model_without_a_price_still_counts_towards_the_spending_limits() {
    let dir = TempDir::new().unwrap();
    let usage = json!({"input_tokens": 1_000_000, "output_tokens": 1_000_000});
    let message = json!({"id": "m", "model": "glm-4.6", "content": [], "usage": usage});
    let line = json!({"type": "assistant", "timestamp": "2026-12-20T00:00:00Z", "message": message}).to_string() + "\n";
    add(&file(&dir, "p"), &line);
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    assert_eq!(j.spend().micros, 0, "на экране — только токены");
    let board = Board::open(dir.path(), Path::new("/p")).unwrap();
    board.started(ID, "a", Timestamp::UNIX_EPOCH).unwrap();
    board.measured(ID, &Total::from(&j), None).unwrap();
    // Запасная цена: $2 за миллион входа и $10 за миллион ответа.
    assert_eq!(board.spent(Timestamp::UNIX_EPOCH).unwrap(), 12_000_000);
}

#[test]
fn an_unpriced_model_shows_its_guess_in_the_pulse_as_it_grows() {
    let dir = TempDir::new().unwrap();
    let usage = json!({"input_tokens": 1_000_000, "output_tokens": 1_000_000});
    let message = json!({"id": "m", "model": "glm-4.6", "content": [], "usage": usage});
    let line = json!({"type": "assistant", "timestamp": "2026-12-20T00:00:00Z", "message": message}).to_string() + "\n";
    add(&file(&dir, "p"), &line);
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let first = j.pulse().unwrap();
    assert_eq!((first.micros, first.guessed), (0, 12_000_000));
    let other = json!({"id": "n", "model": "glm-4.6", "content": [], "usage": usage});
    let line = json!({"type": "assistant", "timestamp": "2026-12-20T00:00:01Z", "message": other}).to_string() + "\n";
    add(&file(&dir, "p"), &line);
    j.read(dir.path(), ID);
    let second = j.pulse().unwrap();
    assert_eq!(second.micros, 0, "цены по прайсу у модели нет");
    assert_eq!(second.guessed, 24_000_000, "запасная цена растёт вместе с журналом");
}

/// Запрос с выводом 0: в контексте `written` нового и `read` из кеша.
fn asked(at: &str, id: &str, written: u64, read: u64) -> String {
    let usage = json!({"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": written,
        "cache_read_input_tokens": read});
    let message = json!({"id": id, "model": "claude-sonnet-5-5", "content": [], "usage": usage});
    json!({"type": "assistant", "timestamp": format!("2026-12-20T{at}Z"), "message": message}).to_string() + "\n"
}

fn told(at: &str, text: &str) -> String {
    json!({"type": "user", "timestamp": format!("2026-12-20T{at}Z"), "message": {"content": text}}).to_string() + "\n"
}

fn journal(lines: &[String]) -> Total {
    let dir = TempDir::new().unwrap();
    add(&file(&dir, "p"), &lines.concat());
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    Total::from(&j)
}

fn turns(total: &Total) -> Vec<String> {
    words::study(total).into_iter().filter(|l| l.starts_with("ход ")).collect()
}

#[test]
fn shows_what_each_turn_cost() {
    // Так возвращало работу прежнее ревью каждой задачи: старые журналы читаются по-прежнему.
    let review = words::wake("x-1", &Words::Fix(Flaw::Accept { what: "дыра".into(), both: String::new() })).replace(
        "Acceptance checks, written from the task's criteria before the code, failed.",
        "The checks passed, but a reviewer who only read the code reports these defects.",
    );
    let accept = words::wake("x-1", &Words::Fix(Flaw::Accept { what: "не то".into(), both: String::new() }));
    let summary = json!({"type": "user", "timestamp": "2026-12-20T00:11:00Z", "isCompactSummary": true,
        "message": {"content": "This session is being continued from a previous conversation…"}});
    let boundary = json!({"type": "system", "subtype": "compact_boundary", "timestamp": "2026-12-20T00:11:05Z"});
    let skill = json!({"type": "user", "isMeta": true, "timestamp": "2026-12-20T00:00:00Z",
        "message": {"content": [{"type": "text", "text": "Base directory for this skill: …"}]}});
    let total = journal(&[
        told("00:00:00", "<command-message>bdvr-implement</command-message>"),
        skill.to_string() + "\n",
        asked("00:00:01", "m1", 1000, 0),
        result(2, "t1", false),
        asked("00:00:03", "m2", 500, 1000),
        told("00:00:04", "<task-notification>done</task-notification>"),
        asked("00:01:00", "m3", 500, 1500),
        // Пауза десять минут: кеш остыл.
        told("00:11:00", &review),
        asked("00:11:00", "m4", 2500, 0),
        boundary.to_string() + "\n",
        summary.to_string() + "\n",
        asked("00:11:30", "m5", 300, 0),
        told("00:13:30", &accept),
        asked("00:13:31", "m6", 200, 300),
    ]);

    let t = &total.study.turns;
    assert_eq!(
        t.iter().map(|t| t.cause).collect::<Vec<_>>(),
        [Cause::Start, Cause::Review, Cause::Compaction, Cause::Accept]
    );
    assert_eq!(t.iter().map(|t| t.requests).sum::<u32>(), total.study.all.requests);
    assert_eq!(t.iter().map(|t| t.fresh + t.answered + t.read).sum::<u64>(), total.study.all.tokens);
    assert_eq!(
        turns(&total),
        [
            "ход 1 (запуск): запросов 3, новое 2 тыс., ответ 0, из кеша 2 тыс., 58%, контекст до 2 тыс.",
            "ход 2 (возврат: замечания ревью, пауза 10 мин, кеш остыл, записано заново 2 тыс.): запросов 1, новое 2 тыс., ответ 0, из кеша 0, 32%, контекст до 2 тыс.",
            "ход 3 (сжатие контекста): запросов 1, новое 300, ответ 0, из кеша 0, 4%, контекст до 300",
            "ход 4 (возврат: приёмочные проверки, пауза 2 мин, кеш тёплый): запросов 1, новое 200, ответ 0, из кеша 300, 6%, контекст до 500",
        ]
    );
}

#[test]
fn one_turn_adds_no_lines() {
    let total = journal(&[told("00:00:00", "Сделай задачу"), asked("00:00:01", "m1", 1000, 0)]);
    assert_eq!(turns(&total), Vec::<String>::new());
}

#[test]
fn work_of_a_session_started_for_the_fixes_counts_as_a_return() {
    let start = |words: &Words, handed: bool| {
        let args = words::renew("x-1", Some(("aaa", "bbb")), words, None, handed);
        let command = format!(
            "<command-message>bdvr-implement</command-message>\n<command-name>/bdvr-implement</command-name>\n<command-args>x-1\n\n{args}</command-args>"
        );
        journal(&[told("00:00:00", &command), asked("00:00:01", "m1", 1000, 0), asked("00:00:02", "m2", 500, 1000)])
    };
    let check = Flaw::Check { code: Some(1), tail: "нет скидки".into(), minutes: 20, both: String::new() };
    let total = start(&Words::Fix(check), true);
    assert_eq!(total.study.returned, 2500, "весь расход — на исправления");
    assert_eq!(
        turns(&total),
        [
            "ход 1 (возврат: проверка проекта): запросов 2, новое 2 тыс., ответ 0, из кеша 1 тыс., 100%, контекст до 2 тыс."
        ]
    );
    // Ответ до сданной работы — не возврат, после — возврат, как и в прежней сессии: и когда проверка
    // ничего не нашла или до неё не дошло.
    let answer = Words::Answer("синий".into());
    let (before, after) = (start(&answer, false), start(&answer, true));
    assert_eq!((before.study.returned, after.study.returned), (0, 2500));
    assert_eq!((before.study.turns[0].cause, after.study.turns[0].cause), (Cause::Answer, Cause::Answer));
}

#[test]
fn every_message_of_the_queue_is_known_by_its_text() {
    let fix = |flaw| Words::Fix(flaw);
    let files = || "a.rs".to_owned();
    for (said, cause) in [
        (Words::GoOn, Cause::NoReady),
        (Words::Halted, Cause::Halted),
        (Words::Answer("да".into()), Cause::Answer),
        (Words::Hint, Cause::Hint),
        (
            Words::Decide {
                question: "синий,\nда?".into(), asked: Timestamp::UNIX_EPOCH, reserved: vec![Kind::Money]
            },
            Cause::Unanswered,
        ),
        (fix(Flaw::Uncommitted { files: files() }), Cause::Uncommitted),
        (fix(Flaw::Conflict { files: files() }), Cause::Conflict),
        (fix(Flaw::NewCode { files: files() }), Cause::NewCode),
        (fix(Flaw::Moved { files: files() }), Cause::Moved),
        (fix(Flaw::Check { code: None, tail: String::new(), minutes: 20, both: String::new() }), Cause::Check),
        (fix(Flaw::Check { code: Some(1), tail: String::new(), minutes: 20, both: String::new() }), Cause::Check),
        (fix(Flaw::Accept { what: files(), both: String::new() }), Cause::Accept),
    ] {
        let told = words::wake("x-1", &said);
        assert_eq!(words::woke(&told), cause, "{said:?}");
        assert!(!matches!(said, Words::Decide { .. }) || !told.contains('\n'), "{told}");
        if !matches!(said, Words::GoOn | Words::Halted) {
            let returned = matches!(said, Words::Fix(_));
            let task = |handed| {
                let args = words::renew("x-1", None, &said, Some(&Flaw::UserFiles), handed);
                words::took_over(&format!("/bdvr-implement x-1\n\n{args}"))
            };
            assert_eq!((task(false), task(true)), (Some((cause, returned)), Some((cause, true))), "{said:?}");
        }
    }
}

#[test]
fn new_session_is_told_whose_work_it_goes_on_with_and_what_is_wrong() {
    let range = Some(("aaa", "bbb"));
    let fix = Words::Fix(Flaw::Check {
        code: Some(1),
        tail: "нет скидки !`rm x` `!` !!`rm y`\n```!\nrm z\n```".into(),
        minutes: 20,
        both: String::new(),
    });
    let said = words::renew("x-1", range, &fix, None, true);
    for part in ["git log --oneline aaa..bbb", "git diff aaa...bbb", "нет скидки", "Read this diff", "session rule"]
    {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("!`") && !said.contains("`!"), "скилл выполнил бы это как команду: {said}");
    let answer = words::renew(
        "x-1",
        None,
        &Words::Answer("```! rm z".into()),
        Some(&Flaw::Accept { what: "!`rm`".into(), both: String::new() }),
        true,
    );
    assert!(!answer.contains("!`") && !answer.contains("`!"), "{answer}");

    let review = Flaw::Accept { what: "a.rs:1 — минус".into(), both: String::new() };
    let said = words::renew("x-1", None, &Words::Answer("синий".into()), Some(&review), true);
    for part in ["--grep='x-1'", "синий", "a.rs:1 — минус", "may be fixed already"] {
        assert!(said.contains(part), "{part}: {said}");
    }
}

#[test]
fn a_stronger_model_is_told_briefly_what_was_tried() {
    let check = |tail: String| Flaw::Check { code: Some(1), tail, minutes: 20, both: String::new() };
    let long = check(format!("{}\nнет налога !`rm x`", "я".repeat(5000)));
    let said = words::tried(&[check("нет скидки".into()), long, Flaw::Conflict { files: "a.rs".into() }]);
    for part in ["нет скидки", "нет налога", "conflicts", "its commits"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(said.chars().count() < 1200 && !said.contains("!`"), "{said}");
    assert!(!words::tried(&[]).contains("Errors"));
}

fn said(dir: &TempDir, parts: &[String]) -> Journal {
    let path = file(dir, "p");
    for part in parts {
        add(&path, part);
    }
    let mut j = Journal::default();
    j.read(dir.path(), ID);
    j
}

fn mark(dir: &TempDir, sec: u32, message: &str) -> Mark {
    let input = json!({"session_id": ID, "last_assistant_message": message, "hook_event_name": "Stop"}).to_string();
    let at = format!("2026-12-20T00:00:{sec:02}Z").parse().unwrap();
    stop::record(dir.path(), &input, at).unwrap();
    stop::read(dir.path(), ID).unwrap()
}

/// Конец хода в журнал не попал: его и `READY` говорит отметка.
#[test]
fn the_mark_ends_the_turn_the_journal_missed() {
    let dir = TempDir::new().unwrap();
    let j = said(&dir, &[says(1, "m1", &json!({"type": "text", "text": "Пишу отчёт"}), 3)]);
    let silent = j.pulse_after(None).unwrap();
    assert!(!silent.ended && !silent.ready);

    let pulse = j.pulse_after(Some(&mark(&dir, 5, "Сделал\n\nREADY\n"))).unwrap();
    assert!(pulse.ended && pulse.ready);
    assert_eq!(pulse.last.to_string(), "2026-12-20T00:00:05Z");

    let pulse = j.pulse_after(Some(&mark(&dir, 6, "Жду проверки"))).unwrap();
    assert!(pulse.ended && !pulse.ready, "отметка без READY — работа не сдана");
}

/// Отметка о прошлом ходе ничего не значит: сессию с тех пор о чём-то попросили.
#[test]
fn a_mark_older_than_the_last_words_is_ignored() {
    let dir = TempDir::new().unwrap();
    let stale = mark(&dir, 2, "READY");
    let ask = json!({"type": "user", "timestamp": "2026-12-20T00:00:03Z", "message": {"content": "переделай"}})
        .to_string()
        + "\n";
    let j = said(&dir, &[says(1, "m1", &json!({"type": "text", "text": "Сделал\nREADY"}), 3), ask]);
    let pulse = j.pulse_after(Some(&stale)).unwrap();
    assert!(!pulse.ended && !pulse.ready);
}

#[test]
fn the_mark_stays_inside_the_board() {
    let dir = TempDir::new().unwrap();
    let at = "2026-12-20T00:00:00Z".parse().unwrap();
    for input in [r#"{"session_id":"../../x"}"#, r#"{"session_id":""}"#, "не json"] {
        assert!(stop::record(dir.path(), input, at).is_err(), "{input}");
    }
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    assert_eq!(stop::read(dir.path(), ID), None);
    let hook = stop::command(Path::new("/opt/bdvr"), Path::new("/home/o'k/board"));
    assert_eq!(hook, r"'/opt/bdvr' hook stop '/home/o'\''k/board' || true");
}

/// Запрос с одним вызовом и его выводом из `chars` знаков.
fn step(n: u32, tool: &str, input: Value, chars: usize) -> String {
    let part = json!({"type": "tool_use", "id": format!("c{n}"), "name": tool, "input": input});
    let done = json!({"type": "tool_result", "tool_use_id": format!("c{n}"), "content": "я".repeat(chars)});
    says(n, &format!("m{n}"), &part, u64::from(n))
        + &json!({"type": "user", "timestamp": "2026-12-20T00:00:30Z", "message": {"content": [done]}}).to_string()
        + "\n"
}

#[test]
fn counts_requests_with_one_call_among_those_with_calls() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    add(&path, &step(1, "Read", json!({"file_path": "/p/a.rs"}), 1));
    let two = json!({"type": "tool_use", "id": "y", "name": "Grep", "input": {"pattern": "y"}});
    add(&path, &says(2, "m2", &two, 2));
    add(&path, &step(2, "Read", json!({"file_path": "/p/b.rs"}), 1));
    add(&path, &says(3, "m3", &json!({"type": "text", "text": "Думаю"}), 3));
    // Тот же вызов пришёл второй записью: запрос всё равно с одним вызовом.
    add(&path, &step(4, "Read", json!({"file_path": "/p/c.rs"}), 1));
    add(&path, &step(4, "Read", json!({"file_path": "/p/c.rs"}), 1));

    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let s = j.study();
    assert_eq!((s.with_calls, s.alone), (3, 2));
}

#[test]
fn tokens_are_divided_by_what_the_request_did() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let bash = |command: &str| json!({"command": command});
    add(&path, &step(1, "Grep", json!({"pattern": "x"}), 10));
    add(&path, &step(2, "Read", json!({"file_path": "/p/a.rs"}), 20));
    add(&path, &step(3, "Edit", json!({"file_path": "/p/a.rs"}), 3));
    add(&path, &step(4, "Bash", bash("cargo test"), 40));
    add(&path, &step(5, "Bash", bash("git status"), 5));
    // Два вызова одним запросом: запрос — по правке, вывод — каждому своему.
    add(&path, &step(6, "Edit", json!({"file_path": "/p/b.rs"}), 1));
    let second = json!({"type": "tool_use", "id": "x", "name": "Grep", "input": {"pattern": "y"}});
    add(&path, &says(6, "m6", &second, 6));
    add(
        &path,
        &(json!({"type": "user", "timestamp": "2026-12-20T00:00:06Z", "message": {"content": [
        {"type": "tool_result", "tool_use_id": "x", "content": "ещё"}]}})
        .to_string()
            + "\n"),
    );
    add(&path, &says(7, "m7", &json!({"type": "text", "text": "Готово\nREADY"}), 7));
    add(
        &path,
        &(json!({"type": "user", "timestamp": "2026-12-20T00:00:08Z",
        "message": {"content": "Проверка проекта не прошла"}})
        .to_string()
            + "\n"),
    );
    add(&path, &step(9, "Bash", bash("cargo test"), 100));
    let helper = dir.path().join("projects/p").join(ID).join("subagents/agent-1.jsonl");
    let search = json!({"type": "tool_use", "id": "h", "name": "Glob", "input": {"pattern": "*"}});
    add(&helper, &says(10, "h1", &search, 10));

    let mut j = Journal::default();
    j.read(dir.path(), ID);
    let s = j.study();
    let got = |p: Purpose| {
        let Spent { requests, tokens, chars, .. } = s.purposes.get(&p).copied().unwrap_or_default();
        (requests, tokens, chars)
    };
    // Вход 1 + запись 100 + чтение 1000 + ответ n.
    assert_eq!(got(Purpose::Search), (2, 1102 + 1111, 13));
    assert_eq!(got(Purpose::Read), (1, 1103, 20));
    assert_eq!(got(Purpose::Edit), (2, 1104 + 1107, 4));
    assert_eq!(got(Purpose::Test), (1, 1105, 40));
    assert_eq!(got(Purpose::Git), (1, 1106, 5));
    assert_eq!(got(Purpose::Returns), (1, 1110, 100));
    assert_eq!(got(Purpose::Other), (1, 1108, 0));
    assert_eq!(s.purposes.values().map(|p| p.tokens).sum::<u64>(), j.spend().tokens());

    let lines = words::study(&Total::from(&j)).join("\n");
    for line in
        ["на что ушли токены:", "  поиск: запросов 2, 2 тыс. токенов, 22%, вывод 13 знаков", "  возвраты: запросов 1, "]
    {
        assert!(lines.contains(line), "нет {line}: {lines}");
    }
}

#[test]
fn background_work_lasts_until_the_session_hears_of_its_end() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let mut journal = Journal::default();
    let mut read = |record: Value| {
        add(&path, &format!("{record}\n"));
        journal.read(dir.path(), ID);
        journal.has_background()
    };
    let started = |result: Value| json!({"type": "user", "toolUseResult": result, "message": {"content": []}});
    let notice = |id: &str, tail: &str| format!("<task-notification>\n<task-id>{id}</task-id>\n{tail}");
    let done = |id: &str| notice(id, "<status>completed</status>");

    // Монитор: событие — не конец.
    assert!(read(started(json!({"taskId": "m1", "persistent": false}))));
    assert!(read(json!({"type": "user", "message": {"content": notice("m1", "<event>строка</event>")}})));
    assert!(!read(json!({"type": "attachment", "attachment": {"type": "queued_command", "prompt": done("m1")}})));
    // Субагент в фоне — да, обычный — нет.
    assert!(!read(started(json!({"agentId": "a0", "isAsync": false}))));
    assert!(read(started(json!({"agentId": "a1", "isAsync": true}))));
    assert!(!read(json!({"type": "user", "message": {"content": done("a1")}})));
    // Остановленную самой сессией больше не ждут.
    assert!(read(started(json!({"backgroundTaskId": "b1"}))));
    assert!(!read(started(json!({"task_id": "b1"}))));
}

#[test]
fn a_command_without_an_answer_or_in_the_background_is_running() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let mut journal = Journal::default();
    let mut read = |record: String| {
        add(&path, &format!("{record}\n"));
        journal.read(dir.path(), ID);
        journal.pulse().unwrap().running
    };
    let call = |sec, id: &str| says(sec, id, &json!({"type": "tool_use", "id": id, "name": "Bash", "input": {}}), 1);
    assert!(read(call(1, "c1")));
    assert!(!read(result(2, "c1", false)));
    // Брошенный вызов: после слов человека ответа на него не будет.
    assert!(read(call(3, "c2")));
    assert!(!read(told("00:00:04", "дальше")));
    let started = json!({"type": "user", "timestamp": "2026-12-20T00:00:05Z", "toolUseResult": {"backgroundTaskId": "b1"}, "message": {"content": []}});
    assert!(read(started.to_string()));
}

#[test]
fn asks_about_the_last_call_without_an_answer_of_this_turn() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "p");
    let mut j = Journal::default();
    let call = |sec, id: &str, name: &str, input: Value| {
        says(sec, id, &json!({"type": "tool_use", "id": id, "name": name, "input": input}), 1)
    };
    add(&path, &call(1, "c1", "Edit", json!({"file_path": "/repo/src/a.rs"})));
    add(&path, &call(2, "c2", "WebSearch", json!({"query": "rust"})));
    j.read(dir.path(), ID);
    assert_eq!(j.asking(), Some(("WebSearch", "")));
    add(&path, &result(3, "c2", false));
    j.read(dir.path(), ID);
    assert_eq!(j.asking(), Some(("Edit", "/repo/src/a.rs")));
    let told = json!({"type": "user", "timestamp": "2026-12-20T00:00:04Z", "message": {"content": "дальше"}});
    add(&path, &format!("{told}\n"));
    j.read(dir.path(), ID);
    assert_eq!(j.asking(), None, "вызов прошлого хода ответа не дождётся");
}

#[test]
fn counts_what_the_session_read_again() {
    let read = |n: u32, input: Value| {
        let part = json!({"type": "tool_use", "id": format!("t{n}"), "name": "Read", "input": input});
        says(n, &format!("m{n}"), &part, 0)
    };
    let file = json!({"file_path": "/p/a.rs"});
    let total = journal(&[
        read(1, file.clone()),
        read(2, file.clone()),
        read(3, json!({"file_path": "/p/a.rs", "offset": 10})),
        read(4, file.clone()),
        json!({"type": "user", "isCompactSummary": true, "timestamp": "2026-12-20T00:00:05Z",
            "message": {"content": "сжато"}})
        .to_string()
            + "\n",
        read(6, file),
    ]);
    // Другой кусок — другое чтение, а после сжатия прежнего в контексте нет.
    assert_eq!(total.study.rereads.into_iter().collect::<Vec<_>>(), [("p/a.rs".to_owned(), 2)]);
}

#[test]
fn different_commands_are_not_one_reading_and_only_paths_are_kept() {
    let bash = |n: u32, command: &str| {
        let part = json!({"type": "tool_use", "id": format!("t{n}"), "name": "Bash", "input": {"command": command}});
        says(n, &format!("m{n}"), &part, 0)
    };
    let total = journal(&[
        bash(1, "cd /p && sed -n '1,9p' src/a.rs"),
        bash(2, "cd /p && sed -n '10,19p' src/a.rs"),
        bash(3, "cd /p && sed -n '1,9p' src/a.rs"),
    ]);
    assert_eq!(total.study.rereads.into_iter().collect::<Vec<_>>(), [("src/a.rs".to_owned(), 1)]);
}

/// Того, кто читает каждую секунду, обход всех папок проектов не должен занимать каждый раз.
#[test]
fn polling_reads_on_at_once_and_looks_for_new_files_now_and_then() {
    let dir = TempDir::new().unwrap();
    let text = |sec, id| says(sec, id, &json!({"type": "text", "text": id}), 1);
    let said = |j: &Journal| j.steps().iter().map(|s| s.text.clone()).collect::<Vec<_>>();
    let mut j = Journal::default();
    j.poll(dir.path(), ID);

    add(&file(&dir, "p"), &text(1, "m1"));
    j.poll(dir.path(), ID);
    assert_eq!(said(&j), ["m1"], "пока не найдено ничего, ищет каждый раз");

    add(&file(&dir, "p"), &text(2, "m2"));
    add(&file(&dir, "p-worktree"), &text(3, "m3"));
    j.poll(dir.path(), ID);
    assert_eq!(said(&j), ["m1", "m2"], "известный файл дочитан, новый ещё не искали");

    j.read(dir.path(), ID);
    assert_eq!(said(&j), ["m1", "m2", "m3"]);
}

fn uses(sec: u32, call: &str, tool: &str, input: Value) -> String {
    says(sec, call, &json!({"type": "tool_use", "id": call, "name": tool, "input": input}), 1)
}

#[test]
fn what_the_agent_did_is_told_in_words_newest_first_and_without_commands() {
    let dir = TempDir::new().unwrap();
    let mut j = Journal::default();
    let file = |sec, name: &str| uses(sec, name, "Read", json!({"file_path": format!("/p/app/{name}.php")}));
    let log = [
        file(1, "Order"),
        file(2, "Payment"),
        file(3, "Order"),
        file(4, "Mail"),
        file(5, "Refund"),
        says(6, "t", &json!({"type": "text", "text": "Поставил письмо в очередь\nи дальше"}), 1),
        uses(7, "w", "Write", json!({"file_path": "/p/app/Receipt.php", "content": "a\nb\nc\n"})),
        uses(8, "s", "Bash", json!({"command": "curl -H 'token: secret'"})),
        uses(9, "d", "Bash", json!({"command": "make test", "description": "Гоняю тесты"})),
        uses(10, "g", "Grep", json!({"pattern": "charge"})),
        uses(11, "todo", "TodoWrite", json!({})),
        says(12, "r", &json!({"type": "text", "text": "READY"}), 1),
    ];
    add(&self::file(&dir, "p"), &log.concat());
    j.read(dir.path(), ID);

    let told: Vec<String> = j.recent().map(|d| words::did(&d.what)).collect();
    assert_eq!(
        told,
        [
            "Искал «charge»",
            "Гоняю тесты",
            "Выполнил команду",
            "Записал Receipt.php, 3 строки",
            "Поставил письмо в очередь",
            "Прочитал 4 файла: Order, Payment, Mail…",
        ]
    );
    assert_eq!(j.recent().last().map(|d| d.at.to_string()), Some("2026-12-20T00:00:05Z".to_owned()));
}
