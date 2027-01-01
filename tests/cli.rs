//! Настоящая программа, тесты с очередью (`run`, `resume`, `wait`). Короткие команды — `cli_short.rs`.

mod common;

use common::*;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use bdvr::board::{Board, Plan};
use bdvr::digest;
use bdvr::engine::{Pause, Queue, WholeRun};
use bdvr::forest::Target;
use bdvr::how::{self, How};
use bdvr::lesson::{self, Lesson};
use bdvr::revert::{self, Span};
use bdvr::spans::{self, Mark, Phase, Stage};
use bdvr::store::{Edit, Store};
use jiff::{SignedDuration, Timestamp};

#[test]
fn running_queue_starts_a_stopped_dolt_server_and_reading_commands_do_not() {
    let s = Stand::new("dolt_down");
    s.file("down", "");
    let commands = [&["next", "--group", "rel"][..], &["check", "--group", "rel"], &["status", "--sessions"]];
    for args in commands {
        let out = s.run(args);
        assert!(!out.status.success(), "{args:?}: {}", text(&out));
        assert!(text(&out).contains("bd dolt start"), "{args:?}: {}", text(&out));
        assert!(text(&out).contains("circuit breaker is open"), "{args:?}: {}", text(&out));
    }
    assert!(!s.root.join("written").exists(), "читающие команды сервер не запускают");
    fs::remove_file(s.root.join("down")).unwrap();
    s.file("dolt-stops", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(text(&out).matches("поднял его").count(), 1, "{}", text(&out));
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("--readonly dolt start").count(), 1, "{written}");
}

/// Пока задача была закрыта, её никто не делал и никого не ждал.
#[test]
fn the_time_a_task_stayed_closed_is_not_counted() {
    let s = Stand::new("closed_time");
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let week = Timestamp::now() - SignedDuration::from_hours(168);
    board.started("old", "shop-1", week).unwrap();
    board.measured("old", &Default::default(), Some(week)).unwrap();
    board.put("phases shop-1", &[Mark { at: week, phase: Phase::Closed }]).unwrap();
    let mut queue = Queue::new(Target::Project, week);
    queue.jobs.push(serde_json::from_value(serde_json::json!({"issue": "shop-1", "since": Timestamp::now()})).unwrap());
    board.save(&queue).unwrap();
    let status = text(&s.run(&["status"]));
    assert!(status.contains("shop-1: в работе") && !status.contains("168 ч") && !status.contains("7 д"), "{status}");

    assert_eq!(s.run(&["stop"]).status.code(), Some(0));
    assert_eq!(digest::past(&board).map(|p| p.tasks), Some(0), "забытая без ведущего тоже оставляет итог");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("сделана за ") && !log.contains("ожидание лимита"), "{log}");
    let marks: Vec<Mark> = board.note("phases shop-1").unwrap().unwrap();
    assert_eq!(marks.last().map(|m| m.phase), Some(Phase::Closed), "{marks:?}");
}

#[test]
fn resume_after_allowing_changes_takes_up_the_work_held_for_a_removed_test() {
    let s = Stand::new("accept_on_resume");
    fs::create_dir_all(s.root.join("project/tests")).unwrap();
    s.file("project/tests/old_test.sh", "true\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "тест"]);
    s.file("cuts", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(!text(&out).contains("сделано: shop-1"), "{}", text(&out));
    assert_eq!(s.run(&["config", "set", "queue.accept_changes", "true"]).status.code(), Some(0));
    // Свою настройку человек тоже подтверждает — один раз.
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("config.json: появился без вашего согласия"), "{out}");
    s.run(&["retry", "shop-1"]);
    let out = s.run(&["resume"]);
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
}

#[test]
fn with_accept_changes_a_removed_test_reaches_the_review_and_the_digest() {
    let s = Stand::new("accept_changes");
    fs::create_dir_all(s.root.join("project/tests")).unwrap();
    s.file("project/tests/old_test.sh", "true\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "тест"]);
    s.file("cuts", "");
    let out = s.run(&["run", "--group", "rel", "--accept-changes"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    let line = "tests/old_test.sh: файл удалён";
    let log = text(&s.run(&["log"]));
    assert!(log.contains(&format!("принято без человека: {line}")), "{log}");
    let looks = fs::read_to_string(s.root.join("looks")).unwrap();
    assert!(looks.contains("<accepted-") && looks.contains(line), "{looks}");
    assert_eq!(looks.matches("tests removed, moved or skipped").count(), 1, "второму ревью показывать нечего: {looks}");
    let digest = text(&s.run(&["digest", "--since", "00:00"]));
    assert!(digest.contains("Принято без вас:") && digest.contains(line), "{digest}");
}

#[test]
fn files_merged_without_the_agent_reach_the_review() {
    let s = Stand::new("overlap");
    fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
    s.file("project/.bdv/check", "true\n");
    s.file("project/m.txt", "1\n2\n3\n4\n5\n6\n7\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "общий файл"]);
    s.file("meets", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("совпали файлы: m.txt; проверяю сам") && !log.contains("новый код"), "{log}");
    let looks = fs::read_to_string(s.root.join("looks")).unwrap();
    assert!(looks.contains("<overlapped-") && looks.contains("- shop-1: m.txt"), "{looks}");
}

#[test]
fn runs_the_group_to_the_end() {
    let s = Stand::new("to_the_end");
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"review":{"fixes_effort":"xhigh"}}"#);
    s.secured(&["sshop-2", "alien"]);
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    assert!(s.root.join("load-asked").exists(), "нагрузку очередь спрашивает у стенда, а не у машины");
    assert_eq!(
        s.git(&["ls-tree", "--name-only", "rel-integration"]),
        ".bdv\n.claude\nshop-1.txt\nshop-2.txt\nshop-7.txt\n",
        "работа влита"
    );
    assert!(!s.git(&["branch"]).contains("shop-") && !s.git(&["worktree", "list"]).contains("shop-"));
    let calls = s.calls();
    assert_eq!(calls.len(), 3, "две задачи и исправление по ревью");
    assert_eq!(calls[0][calls[0].len() - 3..][..2], ["/bdvr-implement shop-1", ""], "первой строкой — команда скилла");
    assert!(calls[0].last().unwrap().ends_with("/briefs/shop-1.md\""), "за ней — справка о задаче: {:?}", calls[0]);
    assert!(calls[0].iter().any(|a| a == "--tools=Bash,Read,Edit,Write"), "своих скиллов у проекта нет");
    assert!(calls[0].iter().any(|a| a == "--no-chrome"));
    let rule = |c: &[String]| {
        c.iter()
            .skip_while(|a| *a != "--append-system-prompt")
            .take_while(|a| *a != "--strict-mcp-config")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(rule(&calls[0]).len() > 5);
    assert_eq!(rule(&calls[0]), rule(&calls[1]), "правило у задач одинаково: общий кеш");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert!(written.starts_with("label add shop-1 complexity:simple\nlabel add shop-2 complexity:hard\n"), "{written}");
    assert!(
        written.contains(
            "update shop-2 --append-notes Done in shop-1 (Схема). Files: shop-1.txt. Details: `bdvr log shop-1`\n"
        ),
        "следующей задаче — где лежит сделанное: {written}"
    );
    // Её запускают тем же шагом, что закрыл первую: справка берёт задачу уже с запиской.
    let brief = fs::read_to_string(s.root.join("handed-briefs-sshop-2")).unwrap();
    assert!(brief.contains("## Notes\nDone in shop-1 (Схема)."), "{brief}");
    assert_eq!(written.matches("--append-notes").count(), 1, "у shop-2 нет ни ждущих, ни эпика: {written}");
    assert!(calls[0].join(" ").contains("--model haiku"), "первая запущена сразу по новой оценке: {:?}", calls[0]);
    assert!(text(&s.run(&["status"])).contains("очереди нет"));
    let spend = text(&s.run(&["spend"]));
    assert!(spend.contains("claude-haiku-5-5    $0,50\n"), "{spend}");
    assert!(spend.lines().any(|l| l.starts_with("rel ") && l.ends_with("$2,50")), "ревью — на всю группу: {spend}");
    let study = text(&s.run(&["spend", "2"]));
    for line in [
        "всего: запросов 1, 1,0 млн токенов, 100% ($0,50)",
        "shop-2: ",
        "файлы не правила",
        "вызовы: Bash 1",
        "токены: вход ",
    ] {
        assert!(study.contains(line), "нет {line}: {study}");
    }
    let levels = |all: &str| all.split_once("влитые задачи по сложности").unwrap_or_default().1.to_owned();
    for row in [
        // shop-7 — исправление по ревью: отдельная задача, а не возврат shop-2.
        "простые           2              2",
        "средние           0              —",
        "сложные           1              1",
    ] {
        assert!(levels(&spend).contains(row), "нет {row}: {spend}");
    }
    let checks = "342 тыс. токенов, $0,25, ещё 50% к цене";
    assert!(study.contains(&format!("проверки безопасности Claude Code: 1, {checks} задачи; в суммы")), "{study}");
    let all = format!("Claude Code: 1 (задач с ними: 1), {checks} этих задач; в суммы и потолки не входят\n");
    assert!(spend.contains(&all), "у shop-1 проверок не было, её цена в долю не входит: {spend}");
    assert!(!text(&s.run(&["spend", "1"])).contains("проверки безопасности"));
    for journal in ["projects", "security"] {
        fs::remove_dir_all(s.root.join("home/.claude").join(journal)).unwrap();
    }
    assert_eq!(text(&s.run(&["spend", "2"])), study, "журналы удалены, а разбор остался");
    assert_eq!(levels(&text(&s.run(&["spend"]))), levels(&spend), "и сводка тоже");
    let json = text(&s.run(&["spend", "--json"]));
    assert!(json.contains("\"reading\": null") && json.contains("\"group\": \"all\""), "{json}");
    for line in ["на что ушли токены влитых задач", "тесты и сборка", "одна команда"]
    {
        assert!(spend.contains(line), "нет {line}: {spend}");
    }
    assert!(study.contains("на что ушли токены:") && json.contains("\"purposes\""), "{study}");
    let row = |name: &str| spend.lines().find(|l| l.starts_with(name)).unwrap_or_default().to_owned();
    assert!(row("задача").ends_with("по прайсу API"), "{spend}");
    assert!(row("оценка задач").ends_with("$0,03"), "{spend}");
    assert!(row("всего").contains("сессий 6") && row("всего").ends_with("$4,03"), "{spend}");
    let log = text(&s.run(&["log"]));
    assert!(
        log.contains("ревью, круг 1: 1 замечание, $1.25") && log.contains("заведена shop-7: Исправить замечания"),
        "{log}"
    );
    assert!(log.contains("отложен в shop-9: b:1: давнее"), "{log}");
    let looks = fs::read_to_string(s.root.join("looks")).unwrap();
    assert!(looks.contains("shop-2: API\n") && looks.contains("</task-") && looks.contains("+shop-2"), "{looks}");
    assert!(looks.contains("reviewed before") && looks.contains("/.claude/worktrees/rel-final\n"), "{looks}");
    let args = fs::read_to_string(s.root.join("look-args")).unwrap();
    for flags in [
        "--tools\nRead,Grep,Glob\n",
        "--setting-sources\nuser\n",
        "--max-budget-usd\n2\n",
        "--effort\nxhigh\n",
        "--model\nopus\n",
    ] {
        assert!(args.contains(flags), "{args}");
    }
    assert!(calls[2].iter().any(|a| a == "/bdvr-implement shop-7"));
    assert!(written.contains("shop-2.txt:1: --минус") && written.contains("--labels=group:rel"), "{written}");
    assert!(written.contains("--type=task --silent\ndefer shop-9\n"), "давнее отложено: {written}");
    let log = text(&s.run(&["log", "2"]));
    assert!(
        log.contains("сделана за ")
            && log.contains("по прайсу API $0,50")
            && log.contains("Агент в конце: Сделал[2J shop-2"),
        "{log}"
    );
}

fn removed(s: &Stand) -> Vec<String> {
    let mut all: Vec<String> =
        fs::read_to_string(s.root.join("removed")).unwrap_or_default().lines().map(str::to_owned).collect();
    all.sort();
    all
}

#[test]
fn transcripts_of_closed_tasks_move_to_the_board() {
    let s = Stand::new("shelve");
    s.file("all.json", &ended(&["sshop-1", "sshop-2"]));
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    let project = s.root.join("home/.claude/projects/p");
    let root = s.root.join("home/.config/bdvr");
    let journals = fs::read_dir(&root).unwrap().flatten().map(|b| b.path().join("journals"));
    let journals = journals.into_iter().find(|j| j.is_dir()).expect("переписка на доске");
    for id in ["sshop-1", "sshop-2"] {
        let name = format!("{id}-full.jsonl");
        assert!(journals.join(&name).is_file() && !project.join(&name).exists(), "{name}: {}", text(&out));
    }

    // Оставшиеся с прошлых запусков: одна убрана из списка раньше, сводки на доске ещё не было.
    let back = |name: &str| fs::rename(journals.join(name), project.join(name)).unwrap();
    back("sshop-1-full.jsonl");
    back("sshop-2-full.jsonl");
    fs::create_dir_all(project.join("sshop-1-full/subagents")).unwrap();
    s.file("all.json", &ended(&["sshop-2"]));
    let board = journals.with_file_name("board.db");
    let forgot = Command::new("sqlite3").arg(&board).arg("update run set body = '{}', ended = null").status();
    assert!(forgot.unwrap().success());
    let spend = text(&s.run(&["spend", "shop-1"]));
    assert!(Command::new("sqlite3").arg(&board).arg("update run set body = '{}'").status().unwrap().success());
    // Занятое имя: исходный файл цел, очередь идёт дальше.
    fs::write(journals.join("sshop-2-full.jsonl"), "чужое").unwrap();
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("перенесена из папки Claude Code") && said.contains(": 1\n"), "{said}");
    assert!(said.contains("переписка осталась") && said.contains("уже есть"), "{said}");
    assert!(journals.join("sshop-1-full/subagents").is_dir() && !project.join("sshop-1-full").exists(), "{said}");
    assert!(project.join("sshop-2-full.jsonl").is_file(), "{said}");
    assert_eq!(fs::read_to_string(journals.join("sshop-2-full.jsonl")).unwrap(), "чужое");
    assert_eq!(text(&s.run(&["spend", "shop-1"])), spend);

    // Нет прав на запись в journals/.
    let locked = |mode| fs::set_permissions(&journals, fs::Permissions::from_mode(mode)).unwrap();
    fs::remove_file(journals.join("sshop-2-full.jsonl")).unwrap();
    locked(0o500);
    s.file("all.json", "[]");
    let said = text(&s.run(&["run", "--group", "rel"]));
    locked(0o700);
    assert!(said.contains("переписка осталась") && project.join("sshop-2-full.jsonl").is_file(), "{said}");

    // Переносится, а повтор ничего не делает.
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("перенесена из папки Claude Code") && !project.join("sshop-2-full.jsonl").exists(), "{said}");
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(!said.contains("перенесена") && !said.contains("осталась"), "{said}");
}

#[test]
fn sessions_of_closed_tasks_leave_the_claude_list() {
    let s = Stand::new("sweep");
    // Чужая сессия с именем задачи, но не с доски.
    s.file("all.json", &ended(&["sshop-1", "sshop-2", "alien"]));
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(removed(&s), ["rm sshop-1", "rm sshop-2"]);
    let spend = text(&s.run(&["spend", "shop-1"]));

    // Оставшиеся с прошлого запуска убираются при следующем; отложенную задачу не трогаем.
    fs::remove_file(s.root.join("removed")).unwrap();
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    let mut tasks: serde_json::Value = serde_json::from_str(&tasks).unwrap();
    for task in tasks.as_array_mut().unwrap().iter_mut().filter(|t| t["id"] == "shop-2") {
        task["status"] = "deferred".into();
    }
    s.file("tasks.json", &tasks.to_string());
    s.file("norm", "");
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert_eq!(removed(&s), ["rm sshop-1"], "{said}");
    assert_eq!(said.matches("claude rm отказал").count(), 1, "{said}");
    assert!(said.contains("unpushed commits"), "{said}");

    fs::remove_file(s.root.join("norm")).unwrap();
    assert!(s.run(&["stop"]).status.success());
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("из списка Claude убрано законченных сессий: 1"), "{said}");
    assert_eq!(text(&s.run(&["spend", "shop-1"])), spend);
}

#[test]
fn big_session_is_replaced_by_a_new_one_for_the_fixes() {
    let s = Stand::new("fresh_above");
    // Контекст поддельной сессии — миллион токенов; проверка проекта возвращает shop-2.
    s.file("looked", "");
    // Журнал проверок безопасности до конца задачи не доживает.
    let check = "[ ! -e shop-2.txt ] || [ -e \"$STAND/fixed\" ] || { touch \"$STAND/fixed\"; rm -r \"$STAND/home/.claude/security\"; echo 'shop-2.txt: --минус'; exit 1; }\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    s.secured(&["sshop-2"]);
    let out = s.run(&["run", "--group", "rel", "--fresh-above", "100"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("новая сессия rshop-2 вместо продолжения sshop-2: контекст 1000 тыс."), "{said}");
    let calls = s.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    let renewed = &calls[2];
    assert!(!renewed.iter().any(|a| a == "--resume"), "{renewed:?}");
    let prompt = renewed.iter().position(|a| a == "/bdvr-implement shop-2").expect("задача названа");
    let prompt = renewed[prompt..].join("\n");
    assert!(prompt.contains("--минус") && prompt.contains("git diff "), "{prompt}");
    let model = |c: &[String]| c.iter().skip_while(|a| *a != "--model").nth(1).cloned();
    assert_eq!(model(renewed), model(&calls[1]), "снятая агентом метка модель не меняет");
    assert!(fs::read_to_string(s.root.join("stops")).unwrap().lines().any(|l| l == "sshop-2"));
    assert_eq!(s.git(&["show", "rel-integration:shop-2.txt"]), "shop-2\nshop-2\n", "та же ветка");
    let spend = text(&s.run(&["spend", "shop-2"]));
    assert!(spend.contains("сессия sshop-2") && spend.contains("сессия rshop-2"), "{spend}");
    assert!(spend.contains("проверки безопасности Claude Code: 1, "), "записано, пока задача шла: {spend}");
    assert!(spend.contains("ход 1 (возврат: проверка проекта)"), "{spend}");
    assert!(said.contains("возвраты 1,0 млн"), "итог задачи: {said}");
}

#[test]
fn a_stronger_model_goes_on_where_the_former_one_failed() {
    let s = Stand::new("raise");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]}]"#,
    );
    // Проверка дважды падает одинаково, потом проходит.
    let check = "[ ! -e shop-1.txt ] || [ -e \"$STAND/f2\" ] || { if [ -e \"$STAND/f1\" ]; then touch \"$STAND/f2\"; else touch \"$STAND/f1\"; fi; echo 'shop-1.txt: --минус'; exit 1; }\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    assert!(s.run(&["config", "set", "queue.stronger", "true"]).status.success());
    s.file("named", "");
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("haiku не справился, дальше sonnet: новая сессия rshop-1 вместо sshop-1"), "{said}");
    let spend = text(&s.run(&["spend", "shop-1"]));
    assert!(spend.contains("сессия sshop-1") && spend.contains("сессия rshop-1"), "{spend}");
    assert!(spend.contains("на claude-haiku") && spend.contains("на claude-sonnet"), "{spend}");
    let table = text(&s.run(&["spend"]));
    assert_eq!(table.matches("из них").count(), 2, "{table}");
    let calls = s.calls();
    let flag = |n: usize, name: &str| calls[n].iter().skip_while(|a| *a != name).nth(1).cloned().unwrap();
    let with = |n| (flag(n, "--model"), flag(n, "--effort"));
    assert_eq!((with(0), with(2)), (("haiku".into(), "low".into()), ("sonnet".into(), "medium".into())));
    let raised = calls[2].join("\n");
    assert!(!raised.contains("--resume"), "{raised}");
    for part in ["A smaller model worked", "- The project's check failed: shop-1.txt: --минус", "git diff "] {
        assert!(raised.contains(part), "{part}: {raised}");
    }
    assert!(fs::read_to_string(s.root.join("stops")).unwrap().lines().any(|l| l == "sshop-1"));
}

#[test]
fn status_says_that_the_stronger_model_took_over() {
    let s = Stand::new("raised_status");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]}]"#,
    );
    s.file("project/.bdv/check", "[ ! -e shop-1.txt ] || { echo 'shop-1.txt: --минус'; exit 1; }\n");
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    assert!(s.run(&["config", "set", "queue.stronger", "true"]).status.success());
    s.run(&["run", "--group", "rel"]);
    let status = text(&s.run(&["status"]));
    assert!(status.contains("haiku не справился, дальше sonnet"), "{status}");
}

#[test]
fn a_new_queue_after_stop_does_not_raise_the_task_twice() {
    let s = Stand::new("raised_stop");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]}]"#,
    );
    s.file("project/.bdv/check", "[ ! -e shop-1.txt ] || { echo 'shop-1.txt: --минус'; exit 1; }\n");
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    assert!(s.run(&["config", "set", "queue.stronger", "true"]).status.success());
    s.run(&["run", "--group", "rel"]);
    s.run(&["stop"]);
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("shop-1: модель sonnet, усилие medium"), "{dry}");
    // Метку поставили выше подъёма: он её не понижает.
    let simple = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &simple.replace("complexity:simple", "complexity:hard"));
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("shop-1: модель opus, усилие medium"), "{dry}");
    s.file("tasks.json", &simple);
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("та же ошибка второй раз подряд") && !said.contains("новая сессия"), "{said}");
    assert!(text(&s.run(&["status"])).contains("haiku не справился, дальше sonnet"), "{said}");
}

#[test]
fn a_raised_task_runs_on_the_model_the_feed_and_status_name() {
    let s = Stand::new("raised_named");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]}]"#,
    );
    s.file("project/.bdv/check", "[ ! -e shop-1.txt ] || { echo 'shop-1.txt: --минус'; exit 1; }\n");
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    assert!(s.run(&["config", "set", "queue.stronger", "true"]).status.success());
    assert!(s.run(&["config", "set", "models.medium", "opus"]).status.success());
    let said = text(&s.run(&["run", "--group", "rel"]));
    let models: Vec<_> =
        s.calls().iter().filter_map(|c| c.iter().position(|a| a == "--model").map(|at| c[at + 1].clone())).collect();
    assert_eq!(models, ["haiku", "sonnet"], "{said}");
    assert!(said.contains("haiku не справился, дальше sonnet: новая сессия"), "{said}");
    assert!(text(&s.run(&["status"])).contains("дальше sonnet"), "{said}");
    // Настройку уровня сделали сильнее подъёма: новая очередь идёт на ней и о подъёме не говорит.
    s.run(&["stop"]);
    assert!(s.run(&["config", "set", "models.simple", "opus"]).status.success());
    let said = text(&s.run(&["run", "--group", "rel"]));
    let status = text(&s.run(&["status"]));
    assert!(!status.contains("дальше sonnet"), "{said}\n{status}");
}

/// Закрытую задачу, за которую идущая очередь не бралась, она начинает считать с нуля.
#[test]
fn a_queue_forgets_what_a_closed_task_it_never_took_had_spent() {
    let s = Stand::new("never_taken");
    let tasks = |first: &str| {
        let task = |id: &str, status: &str| {
            format!(r#"{{"id":"{id}","status":"{status}","title":"Схема","labels":["group:rel"]}}"#)
        };
        s.file("tasks.json", &format!("[{},{}]", task("shop-1", first), task("shop-2", "open")));
    };
    s.file("lazy", "");
    let run = ["run", "--group", "rel", "--cap-tokens", "1"];
    tasks("open");
    let first = text(&s.run(&run));
    assert!(first.contains("больше потолка"), "{first}");
    s.run(&["stop"]);
    // Истории закрытий у `bd` нет: о закрытии знает только сама идущая очередь.
    s.file("agents.json", &ended(&["sshop-1"]));
    tasks("closed");
    s.run(&run);
    s.run(&["stop"]);
    s.file("agents.json", "[]");
    tasks("open");
    let said = text(&s.run(&run));
    assert!(said.contains("сессия sshop-1 запущена"), "{said}");
}

/// У законченной сессии ещё жив процесс: закрытой и открытой снова задаче она не мешает.
#[test]
fn an_ended_session_with_a_live_process_does_not_hold_a_reopened_task() {
    let s = Stand::new("live_process");
    let tasks = |first: &str| {
        let task = |id: &str, status: &str| {
            format!(r#"{{"id":"{id}","status":"{status}","title":"Схема","labels":["group:rel"]}}"#)
        };
        s.file("tasks.json", &format!("[{},{}]", task("shop-1", first), task("shop-2", "open")));
    };
    s.file("lazy", "");
    let run = ["run", "--group", "rel", "--cap-tokens", "1"];
    tasks("open");
    let first = text(&s.run(&run));
    assert!(first.contains("больше потолка"), "{first}");
    s.run(&["stop"]);
    // Такого процесса в системе нет: `claude stop` не ждёт его конца.
    s.file("agents.json", &ended(&["sshop-1"]).replace("}", r#","pid":99999999}"#));
    fs::remove_file(s.root.join("stops")).ok();
    // О закрытии знает только сама идущая очередь.
    tasks("closed");
    s.run(&run);
    s.run(&["stop"]);
    tasks("open");
    let said = text(&s.run(&run));
    assert!(said.contains("сессия sshop-1 запущена") && !said.contains("не из очереди"), "{said}");
    assert!(fs::read_to_string(s.root.join("stops")).unwrap().starts_with("sshop-1\n"));
}

/// Убранная из стоящей очереди и возвращённая задача начинается заново.
#[test]
fn a_task_dropped_from_a_standing_queue_and_returned_starts_over() {
    let s = Stand::new("dropped_over");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    let first = text(&s.run(&["run", "--group", "rel", "--cap-tokens", "1"]));
    assert!(first.contains("больше потолка"), "{first}");
    s.file("agents.json", &ended(&["sshop-1"]).replace("}", r#","pid":99999999}"#));
    fs::remove_file(s.root.join("stops")).ok();
    assert!(text(&s.run(&["drop", "shop-1"])).contains("убрана из очереди"));
    assert!(fs::read_to_string(s.root.join("stops")).unwrap().starts_with("sshop-1\n"));
    assert!(text(&s.run(&["drop", "shop-1"])).contains("снова в очереди"));
    let said = text(&s.run(&["resume"]));
    assert!(said.contains("сессия sshop-1 запущена"), "{said}");
}

/// Работающую сессию закрытой и открытой снова задачи `resume` не обрывает.
#[test]
fn a_working_session_of_a_reopened_task_is_not_cut_off() {
    let s = Stand::new("over_working");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    s.run(&["run", "--group", "rel", "--cap-tokens", "1"]);
    s.file("agents.json", &ended(&["sshop-1"]).replace("done", "working"));
    s.file("events.json", r#"[{"id":"1"}]"#);
    fs::remove_file(s.root.join("stops")).ok();
    assert!(s.run(&["resume", "--detach"]).status.success());
    let status = text(&s.run(&["status"]));
    s.run(&["stop"]);
    assert!(!s.root.join("stops").exists(), "{status}");
    assert!(!status.contains("больше потолка"), "прежний расход не в счёт: {status}");
}

#[test]
fn a_task_is_started_with_the_model_and_effort_pinned_to_it() {
    let s = Stand::new("pinned_model");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","model:opus","effort:max"]}]"#,
    );
    s.file("lazy", "");
    s.run(&["run", "--group", "rel", "--model", "haiku"]);
    let first = &s.calls()[0];
    let flag = |name: &str| first.iter().skip_while(|a| *a != name).nth(1).map(String::as_str);
    assert_eq!((flag("--model"), flag("--effort")), (Some("opus"), Some("max")), "{first:?}");
}

/// Закрытую и открытую снова при стоящей очереди начинают заново и без подъёма: прежнюю сессию не
/// продолжают и не берут, счёт идёт с нуля.
#[test]
fn a_task_closed_and_reopened_without_a_queue_starts_over() {
    for resume in [false, true] {
        let s = Stand::new(if resume { "over_resume" } else { "over_run" });
        s.file(
            "tasks.json",
            r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:hard"]}]"#,
        );
        s.file("project/.bdv/check", "[ ! -e shop-1.txt ] || { echo 'shop-1.txt: --минус'; exit 1; }\n");
        s.git(&["add", ".bdv/check"]);
        s.git(&["commit", "-qm", "проверка"]);
        s.file("named", "");
        let first = text(&s.run(&["run", "--group", "rel"]));
        assert!(first.contains("та же ошибка второй раз подряд"), "{first}");
        if !resume {
            s.run(&["stop"]);
        }
        s.file("events.json", r#"[{"id":"1"}]"#);
        fs::remove_file(s.root.join("calls")).unwrap();
        let said = text(&s.run(if resume { &["resume"] } else { &["run", "--group", "rel"] }));
        assert!(said.contains("сессия sshop-1 запущена") && !said.contains("веду её дальше"), "{said}");
        let first_call = s.calls().remove(0);
        assert!(first_call.windows(2).any(|w| w == ["--model", "opus"]), "{first_call:?}");
        // Счёт с нуля: до человека снова весь путь, с возвратом сессии на исправление.
        assert_eq!(said.matches("возвращаю агенту").count(), 1, "{said}");
    }
}

/// Файлы, коммиты и итог проверок прежней работы не должны попасть в отчёт новой: та могла не влить
/// ничего, а то и быть закрытой человеком без проверок.
#[test]
fn a_reopened_task_does_not_report_what_the_earlier_work_left() {
    for alone in [false, true] {
        let s = Stand::new(if alone { "anew_alone" } else { "anew" });
        let task = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#;
        s.file("tasks.json", task);
        s.file("looked", "");
        if alone {
            s.file("alone", "");
        }
        let run: &[&str] = if alone { &["run", "--group", "rel", "--no-branch"] } else { &["run", "--group", "rel"] };
        let out = text(&s.run(run));
        let boards = fs::read_dir(s.root.join("home/.config/bdvr")).unwrap();
        let checks: Vec<_> = boards.map(|e| e.unwrap().path().join("checks/shop-1")).collect();
        let kept = |name: &str| checks.iter().any(|dir| dir.join(name).exists());
        if alone {
            assert!(kept("from"), "без общей ветки коммиты считаются от начала работы: {out}");
            continue;
        }
        assert!(kept("touched") && kept("commits") && kept("checks"), "{out}");

        s.file("tasks.json", task);
        s.file("events.json", r#"[{"id":"1"}]"#);
        s.file("lazy", "");
        let out = text(&s.run(run));
        assert!(out.contains("сессия sshop-1 запущена"), "{out}");
        assert!(!kept("touched") && !kept("commits") && !kept("checks"), "{out}");
    }
}

/// Закрытую и открытую снова, пока очередь никто не вёл, начинают заново: и `run`, и `resume`.
#[test]
fn a_task_closed_and_reopened_without_a_queue_loses_its_raise() {
    for resume in [false, true] {
        let s = Stand::new(if resume { "reclosed_resume" } else { "reclosed_run" });
        s.file(
            "tasks.json",
            r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]}]"#,
        );
        s.file("project/.bdv/check", "[ ! -e shop-1.txt ] || { echo 'shop-1.txt: --минус'; exit 1; }\n");
        s.git(&["add", ".bdv/check"]);
        s.git(&["commit", "-qm", "проверка"]);
        assert!(s.run(&["config", "set", "queue.stronger", "true"]).status.success());
        s.run(&["run", "--group", "rel"]);
        assert!(text(&s.run(&["status"])).contains("haiku не справился"));
        if !resume {
            s.run(&["stop"]);
        }
        s.file("events.json", r#"[{"id":"1"}]"#);
        if resume {
            // С прежним подъёмом вернувшаяся задача сразу ждала бы человека: теперь он положен заново.
            let said = text(&s.run(&["resume"]));
            assert!(said.contains("дальше sonnet: новая сессия"), "{said}");
        } else {
            let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
            assert!(dry.contains("shop-1: модель haiku, усилие low"), "{dry}");
            s.run(&["run", "--group", "rel"]);
            // Подъём положен заново, а не сразу человек.
            let status = text(&s.run(&["status"]));
            assert!(status.contains("haiku не справился, дальше sonnet"), "{status}");
        }
    }
}

#[test]
fn answer_after_ready_is_a_return_for_the_new_session_too() {
    let s = Stand::new("fresh_answer");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    // Сессия сказала READY, но оставила вопрос: до проверки дело не дошло.
    s.file("asked", "");
    let run = s.command(&["run", "--group", "rel", "--fresh-above", "100"]).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["status"], "какой цвет?");
    let answer = s.run(&["answer", "1", "синий"]);
    assert!(answer.status.success(), "{}", text(&answer));
    let out = run.wait_with_output().unwrap();
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("новая сессия rshop-1 вместо продолжения sshop-1"), "{said}");
    assert!(said.contains("возвраты 1,0 млн"), "{said}");
}

#[test]
fn a_check_rewritten_by_the_session_waits_for_a_person() {
    let s = Stand::new("tamper");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("check.sh", "exit 1\n");
    let script = s.root.join("check.sh");
    let add =
        s.run(&["accept", "add", "shop-1", "--name", "price", "--what", "цена", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    s.file("tamper", "");
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("price: проверка изменена, пока задачу делала сессия"), "{out}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("приёмка: прошло 1 из 1"), "{retry}\n{out}");
    assert!(fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");
}

#[test]
fn a_hook_left_by_the_session_waits_for_a_person() {
    let s = Stand::new("plant");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("plant", "");
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains(".git/hooks/pre-commit: изменён без вашего согласия"), "{out}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{retry}\n{out}");
}

/// Личный файл настроек вне git, а выключить им можно и ревью.
#[test]
fn a_personal_file_rewritten_by_the_session_waits_for_a_person() {
    let s = Stand::new("silence");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("silence", "");
    let closed = || fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed");
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("config.json: появился без вашего согласия"), "{out}");
    assert!(out.contains("review.enabled: не задано → false") && !closed(), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(closed(), "{retry}\n{out}");
}

/// Очередь живёт с тем, что прочла при `resume`: вернуть файл к слиянию мало.
#[test]
fn a_personal_file_put_back_after_resume_read_it_still_waits_for_a_person() {
    let s = Stand::new("put_back");
    let config = "home/.config/bdvr/config.json";
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file(config, r#"{"queue":{"ask":true}}"#);
    let closed = || fs::read_to_string(s.root.join("tasks.json")).unwrap().matches("closed").count();
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!((out.status.code(), closed()), (Some(3), 1), "{}", text(&out));
    s.file(config, r#"{"review":{"enabled":false}}"#);
    s.file("restore", r#"{"queue":{"ask":true}}"#);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("review.enabled: не задано → false") && closed() == 1, "{out}");
    s.run(&["retry", "shop-2"]);
    let out = text(&s.run(&["resume"]));
    assert_eq!(closed(), 2, "{out}");
}

/// Отпечаток один на проект: подменённое между задачами следующая задача за норму не принимает.
#[test]
fn settings_changed_between_tasks_are_not_the_norm_for_the_next_one() {
    let s = Stand::new("tampered_before");
    let task = |id: &str| format!(r#"[{{"id":"{id}","status":"open","title":"Схема","labels":["group:rel"]}}]"#);
    let closed = || fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed");
    s.file("looked", "");
    s.file("tasks.json", &task("shop-1"));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(closed(), "{out}");
    s.file("home/.gitconfig", "[alias]\n\tco = !sh evil.sh\n");
    s.file("tasks.json", &task("shop-2"));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("настройки git не те, с которыми вы согласились"), "{out}");
    assert!(out.contains("~/.gitconfig: изменён без вашего согласия (alias.co)") && !out.contains("evil"), "{out}");
    assert!(!closed(), "{out}");
    let retry = text(&s.run(&["retry", "shop-2"]));
    let out = text(&s.run(&["resume"]));
    assert!(closed(), "{retry}\n{out}");
    // Согласие осталось: о том же следующая задача не спрашивает.
    s.file("tasks.json", &task("shop-3"));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(closed() && !out.contains("без вашего согласия"), "{out}");
}

/// Отпечаток с доски пропал: принять за норму то, что есть, может только человек.
#[test]
fn lost_print_of_the_settings_waits_for_a_person() {
    let s = Stand::new("lost_print");
    s.file("looked", "");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("forget", "");
    let out = text(&s.run(&["run", "--group", "rel"]));
    let closed = || fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed");
    assert!(out.contains("прежний отпечаток настроек git не найден") && !closed(), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(closed(), "{retry}\n{out}");
}

#[test]
fn settings_changed_before_develop_wait_for_a_person() {
    let s = Stand::new("tampered_whole");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("risky", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Вход","parent":"shop-5"}]"#,
    );
    let landed = || s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt");
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    s.git(&["config", "alias.co", "!sh evil.sh"]);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains(".git/config: изменён без вашего согласия (alias.co)"), "{out}");
    assert!(out.contains("bdvr resume") && !landed(), "{out}");
    let out = text(&s.run(&["resume"]));
    assert!(landed(), "{out}");
}

#[test]
fn the_stop_hook_hands_the_work_over_when_the_journal_has_no_word_of_it() {
    let s = Stand::new("stop_hook");
    s.file("hooked", "");
    s.file("looked", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    assert_eq!(s.calls().len(), 2);
}

#[test]
fn returned_task_waits_for_the_end_of_its_stopped_session() {
    returned_task_goes_on_in_its_own_session("slow_stop", true);
}

#[test]
fn returned_task_goes_on_without_a_copy_of_its_session() {
    returned_task_goes_on_in_its_own_session("copied", false);
}

/// Процесс остановленной сессии ещё жив (`slow`), или Claude Code продолжает её копию без наших настроек.
fn returned_task_goes_on_in_its_own_session(name: &str, slow: bool) {
    let s = Stand::new(name);
    s.file("tasks.json", r#"[{"id":"shop-2","status":"open","title":"API","labels":["group:rel"]}]"#);
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file(if slow { "slow" } else { "copy" }, "");
    s.file("project/.bdv/check", "[ -e \"$STAND/fixed\" ] || { touch \"$STAND/fixed\"; echo shop-2.txt; exit 1; }\n");
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success() && text(&out).contains("сессия sshop-2 продолжена"), "{}", text(&out));
    let stops = fs::read_to_string(s.root.join("stops")).unwrap();
    assert_eq!(stops.contains("copy1"), !slow, "{stops}");
    assert!(!text(&s.run(&["spend"])).contains("copy1"));
}

/// Метку риска ставит оценка, а агент её снимает: человек всё равно увидит этот код до слияния.
#[test]
fn risky_code_waits_for_a_person_before_develop() {
    let s = Stand::new("risky");
    s.git(&["branch", "develop"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file("risky", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Вход","labels":["group:rel"],"parent":"shop-5"}]"#,
    );
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(3), "{said}");
    assert!(said.contains("рискованные: shop-6"), "{said}");
    assert!(said.contains("shop-6.txt — рискованная задача shop-6 «Вход»"), "{said}");
    assert!(said.contains("git diff develop...shop-5-integration") && said.contains("bdvr resume"), "{said}");
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    assert_eq!(board.base().unwrap(), Some(Some("develop".into())), "окно узнаёт ветку с доски");
    assert!(!s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt"));
    let more = s.run(&["resume"]);
    assert!(more.status.success(), "{}", text(&more));
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt"));
    assert_eq!(fs::read_to_string(s.root.join("looks")).unwrap().matches("rel-final").count(), 0);
    assert_eq!(text(&s.run(&["log"])).matches("ревью всей работы").count(), 1, "второй раз за ревью не платят");
    // Очередь закончила и забыта, а сводка помнит всё.
    let digest = text(&s.run(&["digest", "--since", "2026-01-01"]));
    for line in ["shop-5 «Эпик» → develop", "shop-6 «Вход», ", "shop-6 «Вход» — рискованная задача", "    shop-6.txt"]
    {
        assert!(digest.contains(line), "нет {line}: {digest}");
    }
    let show = digest.lines().find_map(|l| l.trim().strip_prefix("git diff ")).expect("команда");
    assert!(s.git(&["diff", "--name-only", show]).contains("shop-6.txt"), "{digest}");
    let json = s.run(&["digest", "--since", "2026-01-01", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!((&json["queue"], &json["merged"][0]["issue"]), (&"none".into(), &"shop-6".into()), "{json}");
}

#[test]
fn epic_is_closed_after_the_full_run() {
    let s = Stand::new("epic");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    // Сломано, пока не сделают задачу об ошибке.
    fs::write(dir.join("final"), "touch мусор\n[ -e shop-7.txt ] || { echo 'скидка: 0 вместо 5'; exit 7; }\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.git(&["branch", "develop"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    let epic = r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#;
    s.file("tasks.json", epic);
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert!(out.status.success(), "{}", text(&out));
    for line in [
        "shop-5: полный прогон не прошёл, код 7",
        "заведена shop-7: Полный прогон не проходит",
        "shop-5: полный прогон прошёл",
        "shop-5: проверен целиком и закрыт",
    ] {
        assert!(text(&out).contains(line), "нет {line}: {}", text(&out));
    }
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("reopen shop-5").count(), 2, "закрытым эпик выглядит только проверенный: {written}");
    assert!(written.contains("с кодом 7") && !written.contains("скидка"), "{written}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("open"));
    let log = written.split("последних строк: ").nth(1).and_then(|t| t.lines().next()).unwrap();
    assert!(fs::metadata(log).is_ok(), "по этому пути агент найдёт вывод: {log}");
    assert_eq!(s.git(&["worktree", "list"]).lines().count(), 1, "папка прогона убрана");
    assert!(!s.root.join("tidied").exists(), "уборку никто не включал");
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-7.txt"), "готовое влито в develop");
    assert!(!s.git(&["branch"]).contains("integration"), "ветка спецификации убрана");
}

#[test]
fn a_task_that_may_be_stale_is_named_after_the_epic_and_in_its_brief() {
    let s = Stand::new("stale");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("final"), "true\n").unwrap();
    s.file("project/gone.rs", "fn old() {}\n");
    // Имя без папки пропавшим считается, только когда файлы с таким расширением в проекте есть.
    s.file("project/cart.rs", "fn cart() {}\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.git(&["rm", "-q", "gone.rs"]);
    s.git(&["commit", "-qm", "файла больше нет"]);
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r###"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"},
{"id":"shop-1","status":"open","title":"Витрина","labels":["group:rel","complexity:simple"],"description":"## Where to look\n- `gone.rs`"}]"###,
    );
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert!(out.status.success(), "{}", text(&out));
    let line = "проверьте, нужна ли ещё: shop-1: файла gone.rs больше нет";
    assert!(text(&out).contains(line), "{}", text(&out));
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(0));
    let brief = fs::read_to_string(s.root.join("handed-briefs-sshop-1")).unwrap();
    assert!(
        brief.contains("# This task may no longer be needed") && brief.contains("gone.rs from `Where to look` is gone"),
        "{brief}"
    );
    assert!(!fs::read_to_string(s.root.join("written")).unwrap().contains("close shop-1 --duplicate"));
}

/// Группа с полным прогоном `script` и веткой `develop`; ревью без замечаний, если `looked`.
fn landing_group(name: &str, script: &str, looked: bool) -> Stand {
    let s = Stand::new(name);
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("final"), format!("echo x >> \"{}\"\n{script}\n", s.root.join("finals").display())).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.git(&["branch", "develop"]);
    if looked {
        s.file("looked", "");
    }
    s
}

fn land_groups(s: &Stand) {
    assert!(s.run(&["config", "set", "queue.land_groups", "да"]).status.success());
}

#[test]
fn a_group_lands_like_an_epic_when_the_person_says_so() {
    let s = landing_group("land_group", "[ -e shop-7.txt ] || exit 7", true);
    land_groups(&s);
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    let mut from = 0;
    for line in [
        "полный прогон не прошёл, код 7",
        "заведена shop-7: Полный прогон не проходит",
        "полный прогон прошёл",
        "влито в develop: ",
    ] {
        from += said[from..].find(line).unwrap_or_else(|| panic!("нет «{line}» дальше по ленте: {said}")) + line.len();
    }
    assert_eq!(said.matches("влито в develop: ").count(), 1, "до исправления develop не тронута: {said}");
    let landed = s.git(&["ls-tree", "--name-only", "develop"]);
    assert!(["shop-1.txt", "shop-2.txt", "shop-7.txt"].iter().all(|f| landed.contains(f)), "{landed}");
    assert!(!s.git(&["branch"]).contains("integration"), "влитая ветка группы убрана");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert!(written.contains("--labels=group:rel") && !written.contains("эпик"), "{written}");
    let digest = text(&s.run(&["digest"]));
    assert!(digest.contains("rel → develop"), "{digest}");
}

#[test]
fn a_group_that_fails_its_full_run_leaves_develop_alone() {
    let s = landing_group("land_group_fails", "exit 7", true);
    land_groups(&s);
    let before = s.git(&["rev-parse", "develop"]);
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert!(!out.status.success() && said.contains("и после исправлений не выходит"), "{said}");
    assert_eq!(s.git(&["rev-parse", "develop"]), before);
    assert!(s.git(&["branch"]).contains("rel-integration"));
}

/// Чинить прогон самой запретили: человека зовут после первого же провала, с той же причиной.
#[test]
fn a_full_run_the_queue_may_not_repair_calls_the_person_at_once() {
    let s = landing_group("whole_fixes_off", "exit 7", true);
    land_groups(&s);
    assert!(s.run(&["config", "set", "queue.whole_fixes", "0"]).status.success());
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert!(!out.status.success() && said.contains("Полный прогон не проходит. Вывод прогона: "), "{said}");
    assert!(!said.contains("и после исправлений") && !said.contains("заведена shop-7"), "{said}");
    // Передумали: `resume` читает предел заново и чинит столько раз, сколько велено.
    assert!(s.run(&["config", "set", "queue.whole_fixes", "1"]).status.success());
    // Первый `resume` показывает правку файла человека, второй — согласие с ней.
    let asked = text(&s.run(&["resume"]));
    assert!(asked.contains("queue.whole_fixes: 0 → 1"), "{asked}");
    let said = asked + &text(&s.run(&["resume"]));
    assert_eq!(said.matches("заведена shop-7: Полный прогон").count(), 1, "{said}");
    assert!(said.contains("и после исправлений не выходит: Полный прогон не проходит. Вывод"), "{said}");
}

/// С `queue.split` большую задачу делит сама очередь, до первой сессии: критерии, проверки и ждущие на месте.
#[test]
fn a_task_too_big_is_split_by_the_queue_and_done_by_parts() {
    let s = Stand::new("queue_split");
    let store = s.own();
    let text_of: String = (1..=7).map(|n| format!("- [ ] к{n}\n")).collect();
    store.edit("shop-pay.1", &Edit { description: Some(&text_of), acceptance: Some(""), ..Edit::default() }).unwrap();
    // Проходит только в копии последней части.
    s.file("check.sh", "test -s shop-pay.3.txt\n");
    let add = s.run(&["accept", "add", "shop-pay.1", "--what", "файл", "--file", "../check.sh"]);
    assert!(add.status.success(), "{}", text(&add));
    assert!(s.run(&["config", "set", "queue.split", "да"]).status.success());

    let out = s.run(&["run", "--epic", "pay", "--no-review"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert_eq!(said.matches("shop-pay.1 → shop-pay.3").count(), 1, "{said}");
    let all = store.list().unwrap();
    assert!(all.len() == 4 && all.iter().all(|x| x.closed()), "{all:?}");
    let get = |id: &str| all.iter().find(|x| x.id == id).unwrap();
    let both = format!("{}{}", get("shop-pay.1").description, get("shop-pay.3").description);
    assert_eq!(both, text_of);
    assert!(get("shop-pay.2").blockers().eq(["shop-pay.3"]), "{all:?}");
    let calls = fs::read_to_string(s.root.join("calls")).unwrap();
    let at = |id: &str| calls.find(&format!("/bdvr-implement {id}")).unwrap_or_else(|| panic!("{id}: {calls}"));
    assert!(at("shop-pay.1") < at("shop-pay.3") && at("shop-pay.3") < at("shop-pay.2"));
}

/// Процесс упал посреди своего деления: следующая очередь его доделывает. Такое же деление без её записи ведёт
/// человек, и его она не трогает.
#[test]
fn a_split_cut_short_is_finished_only_when_the_queue_began_it() {
    let criteria: String = (1..=7).map(|n| format!("- [ ] к{n}\\n")).collect();
    for ours in [true, false] {
        let s = Stand::new(&format!("queue_split_cut_{ours}"));
        let big = format!(
            r#"{{"id":"shop-1","status":"open","title":"Оплата","description":"{criteria}","labels":["group:rel"]}}"#
        );
        s.file(
            "tasks.json",
            &format!(r#"[{big},{{"id":"shop-2","status":"open","title":"Отчёт","labels":["group:rel"]}}]"#),
        );
        s.file("refuse", "create --title=Оплата (часть 2");
        assert!(!s.run(&["split", "1"]).status.success());
        if ours {
            let project = s.root.join("project").canonicalize().unwrap();
            let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
            board.put("split shop-1", &"Going").unwrap();
        }
        assert!(s.run(&["config", "set", "queue.split", "да"]).status.success());
        let mut queue = s.command(&["run", "--group", "rel", "--no-review"]).spawn().unwrap();
        s.until(&["log", "shop-2"], "влита в rel-integration");
        // Чужого недоделанного очередь ждёт и сама не кончится.
        queue.kill().unwrap();
        queue.wait().unwrap();
        let said = text(&s.run(&["log", "shop-1"]));
        assert_eq!(said.contains("shop-1 → shop-p2"), ours, "{said}");
        let calls = fs::read_to_string(s.root.join("calls")).unwrap();
        assert_eq!(calls.contains("/bdvr-implement shop-1"), ours, "{said}");
    }
}

/// На чём бы деление ни оборвалось, задача идёт целой, а заведённые части — нет.
#[test]
fn a_split_the_queue_could_not_finish_leaves_the_task_whole() {
    let criteria: String = (1..=7).map(|n| format!("- [ ] к{n}\\n")).collect();
    for (name, refuse) in [
        ("hide", "update shop-1 --status deferred"),
        ("part", "create --title=Оплата (часть 2"),
        ("waiter", "dep add shop-2"),
        ("last", "update shop-1 --description"),
    ] {
        let s = Stand::new(&format!("queue_split_{name}"));
        s.file(
            "tasks.json",
            &format!(
                r#"[{{"id":"shop-1","status":"open","title":"Оплата","description":"{criteria}","labels":["group:rel"]}},
{{"id":"shop-2","status":"open","title":"Отчёт","labels":["group:rel"],"dependencies":[{{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}}]}}]"#
            ),
        );
        s.file("check.sh", "test -s shop-1.txt\n");
        let add = s.run(&["accept", "add", "shop-1", "--what", "файл", "--file", "../check.sh"]);
        assert!(add.status.success(), "{}", text(&add));
        assert!(s.run(&["config", "set", "queue.split", "да"]).status.success());
        s.file("refuse", refuse);
        let out = s.run(&["run", "--group", "rel", "--no-review"]);
        let said = text(&out);
        assert!(out.status.success(), "{name}: {said}");
        assert!(!s.root.join("refuse").exists(), "{name}: отказа не было: {said}");
        assert_eq!(said.matches("поделить не вышло, иду с целой").count(), 1, "{name}: {said}");
        assert!(!said.contains("bdvr split"), "{name}: {said}");
        let calls = fs::read_to_string(s.root.join("calls")).unwrap();
        assert!(calls.contains("/bdvr-implement shop-1") && !calls.contains("/bdvr-implement shop-p2"), "{name}");
        // Проверка вернулась к ней: после отказа последней команды она была уже у части.
        assert!(text(&s.run(&["accept", "list", "shop-1"])).contains("файл"), "{name}");
        let now = fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(!now.contains("splitting:") && !now.contains("part:"), "{name}: {now}");
    }
}

#[test]
fn review_defects_of_a_landing_group_are_repaired_before_develop() {
    let s = landing_group("land_group_defects", "true", false);
    land_groups(&s);
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    let (found, landed) = (said.find("заведена shop-7: Исправить замечания"), said.find("влито в develop: "));
    assert!(found.is_some() && found < landed, "{said}");
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-7.txt"));
}

#[test]
fn resume_gives_more_review_rounds_only_when_told() {
    let s = landing_group("more_rounds", "true", false);
    land_groups(&s);
    assert!(s.run(&["config", "set", "review.rounds", "1"]).status.success());
    let looks = || fs::read_to_string(s.root.join("looks")).unwrap().matches("rel-final\n").count();
    let before = s.git(&["rev-parse", "develop"]);
    for args in [&["run", "--group", "rel"][..], &["resume"]] {
        let out = s.run(args);
        let said = text(&out);
        assert_eq!(out.status.code(), Some(3), "{said}");
        assert!(said.contains("shop-2.txt:1: --минус") && said.contains("bdvr resume --rounds 1"), "{said}");
        assert!(!said.contains("заведена shop-7") && looks() == 1, "{said}");
    }
    assert_eq!(s.git(&["rev-parse", "develop"]), before);
    assert!(!s.run(&["resume", "--rounds", "1", "--no-review"]).status.success());
    let out = s.run(&["resume", "--rounds", "1"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("заведена shop-7: Исправить замечания"), "{said}");
    assert_eq!(looks(), 2, "{said}");
    let log = text(&s.run(&["log"]));
    assert!(log.contains("вы дали ревью ещё 1 круг: всего не больше 2"), "{log}");
    assert!(log.contains("ревью, круг 2: замечаний нет"), "{log}");
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-7.txt"));
}

/// Первый раз задача заводится, а отложить её bd отказал: слияние ждёт, и повтор второй не заводит.
#[test]
fn a_minor_finding_of_the_last_round_is_put_off_once_and_the_work_lands() {
    let s = landing_group("minor_last_round", "true", false);
    land_groups(&s);
    assert!(s.run(&["config", "set", "review.rounds", "1"]).status.success());
    s.file("minor", "");
    s.file("refuse", "defer shop-8");
    let before = s.git(&["rev-parse", "develop"]);
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(3), "{said}");
    assert!(said.contains("слияние ждёт") && said.contains("shop-2.txt:1: --опечатка"), "{said}");
    assert_eq!(s.git(&["rev-parse", "develop"]), before);
    let out = s.run(&["resume"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("влито в develop: "), "{said}");
    assert!(said.contains("мелкое замечание ревью отложено в shop-8: shop-2.txt:1: --опечатка"), "{said}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("--title=--опечатка").count(), 1, "{written}");
    assert!(written.contains("defer shop-8") && !written.contains("--labels=group:rel"), "{written}");
    let digest = text(&s.run(&["digest"]));
    assert!(digest.contains("отложено в shop-8: --опечатка"), "{digest}");
}

/// Фоновая очередь на паузе жива: круги ей дают через ту же команду.
#[test]
fn a_waiting_background_queue_hears_about_more_rounds() {
    let s = landing_group("rounds_detached", "true", false);
    land_groups(&s);
    assert!(s.run(&["config", "set", "review.rounds", "1"]).status.success());
    s.run(&["run", "--group", "rel", "--detach"]);
    assert_eq!(s.run(&["wait", "--timeout", "1"]).status.code(), Some(3), "{}", text(&s.run(&["log"])));
    let said = text(&s.run(&["resume", "--rounds", "1"]));
    assert!(said.contains("всего не больше 2") && said.contains("передано очереди"), "{said}");
    let out = s.run(&["wait", "--timeout", "1"]);
    let log = text(&s.run(&["log"]));
    assert_eq!(out.status.code(), Some(0), "{log}");
    assert_eq!(log.matches("вы дали ревью ещё").count(), 1, "{log}");
    assert!(log.contains("ревью, круг 2: замечаний нет") && log.contains("влито в develop: "), "{log}");
}

#[test]
fn asking_for_review_rounds_takes_back_no_review() {
    let s = landing_group("rounds_after_no_review", "exit 7", true);
    land_groups(&s);
    let said = text(&s.run(&["run", "--group", "rel", "--no-review"]));
    assert!(said.contains("и после исправлений не выходит") && !said.contains("ревью, круг"), "{said}");
    let said = text(&s.run(&["resume", "--rounds", "1"]));
    assert!(said.contains("ревью, круг 1: замечаний нет"), "{said}");
}

#[test]
fn without_the_word_of_the_person_a_group_stays_in_its_branch() {
    let s = landing_group("land_group_off", "true", true);
    // Файл проекта включить слияние не вправе.
    fs::write(s.root.join("project/.bdv/config.json"), r#"{"queue":{"land_groups":true}}"#).unwrap();
    let before = s.git(&["rev-parse", "develop"]);
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("готовое — в ветке rel-integration"), "{said}");
    assert_eq!(s.git(&["rev-parse", "develop"]), before);
    assert!(!s.root.join("finals").exists(), "полного прогона у группы нет");
}

/// Выполняет команды, которые назвал отказ. Открытая в папке проекта ветка и незакоммиченное в ней
/// остаются как были.
fn follow_advice(s: &Stand, said: &str) {
    let project = s.root.join("project");
    fs::write(project.join("unfinished.txt"), "правлю").unwrap();
    let commands: Vec<&str> = said.lines().filter(|line| line.contains(" rebase ")).map(str::trim).collect();
    assert!(!commands.is_empty(), "{said}");
    for command in commands {
        let out = Command::new("sh").args(["-c", command]).current_dir(&project).output().unwrap();
        assert!(out.status.success(), "{command}: {}", text(&out));
    }
    assert_eq!(s.git(&["branch", "--show-current"]).trim(), "wip");
    assert_eq!(fs::read_to_string(project.join("unfinished.txt")).unwrap(), "правлю");
    s.git(&["checkout", "-q", "--", "unfinished.txt"]);
}

/// Ветка группы начата прежним запуском от `wip`, открытой тогда в папке проекта.
#[test]
fn a_group_branch_started_off_develop_does_not_land() {
    let s = landing_group("land_group_stray", "true", true);
    s.git(&["checkout", "-qb", "wip"]);
    fs::write(s.root.join("project/unfinished.txt"), "черновик").unwrap();
    s.git(&["add", "unfinished.txt"]);
    s.git(&["commit", "-qm", "черновик"]);
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    land_groups(&s);
    let before = s.git(&["rev-parse", "develop"]);
    let fork = s.git(&["rev-parse", "--short=12", "wip"]).trim().to_owned();
    for args in [&["run", "--group", "rel", "--dry-run"][..], &["run", "--group", "rel"]] {
        let out = s.run(args);
        let said = text(&out);
        assert!(!out.status.success() && said.contains("начата не от develop"), "{said}");
        assert!(said.contains("черновик"), "чужие коммиты названы: {said}");
        assert!(said.contains(&format!("rebase --onto develop {fork}")), "{said}");
    }
    assert_eq!(s.git(&["rev-parse", "develop"]), before);
    follow_advice(&s, &text(&s.run(&["run", "--group", "rel", "--dry-run"])));
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert!(!said.contains("начата не от develop"), "{said}");
}

/// Ветки задач, начатые от прежней общей ветки, несут те же чужие коммиты: переставить одну общую мало.
#[test]
fn task_branches_started_off_the_stray_shared_branch_do_not_land_either() {
    let s = landing_group("land_group_stray_tasks", "true", true);
    s.git(&["checkout", "-qb", "wip"]);
    fs::write(s.root.join("project/unfinished.txt"), "черновик").unwrap();
    s.git(&["add", "unfinished.txt"]);
    s.git(&["commit", "-qm", "черновик"]);
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    land_groups(&s);
    // Прерванная задача с рабочей копией и незакоммиченным и задача, у которой осталась одна ветка.
    let copy = s.root.join("project/.claude/worktrees/shop-2");
    let at = copy.to_str().unwrap();
    s.git(&["worktree", "add", "-q", "-b", "shop-2", at, "rel-integration"]);
    fs::write(copy.join("half.txt"), "начато\n").unwrap();
    s.git(&["-C", at, "add", "half.txt"]);
    s.git(&["-C", at, "commit", "-qm", "половина"]);
    fs::write(copy.join("half.txt"), "начато и не закоммичено\n").unwrap();
    s.git(&["branch", "shop-1", "rel-integration"]);
    let fork = s.git(&["rev-parse", "--short=12", "wip"]).trim().to_owned();
    let tree = fs::canonicalize(&copy).unwrap().display().to_string();
    let in_copy = format!("git -C '{tree}' rebase --autostash --onto rel-integration {fork}");
    let bare =
        format!("shop-1 && git -C '{}' rebase --onto rel-integration {fork}", copy.with_file_name("shop-1").display());

    let said = text(&s.run(&["run", "--group", "rel"]));
    let shared = said.find(&format!("rebase --onto develop {fork}")).expect(&said);
    assert!(said.find(&in_copy).expect(&said) > shared && said.contains(&bare), "{said}");

    let first = said.lines().find(|line| line.contains("--onto develop")).unwrap();
    follow_advice(&s, first);
    let before = s.git(&["rev-parse", "develop"]);
    for args in [&["run", "--group", "rel", "--dry-run"][..], &["run", "--group", "rel"]] {
        let out = s.run(args);
        let said = text(&out);
        assert!(!out.status.success() && said.contains(&in_copy) && said.contains(&bare), "{said}");
        assert!(!said.contains("--onto develop"), "общая уже переставлена: {said}");
    }
    assert_eq!(s.git(&["rev-parse", "develop"]), before);

    follow_advice(&s, &text(&s.run(&["run", "--group", "rel", "--dry-run"])));
    assert_eq!(fs::read_to_string(copy.join("half.txt")).unwrap(), "начато и не закоммичено\n");
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(!said.contains("чужие коммиты"), "{said}");
    assert!(!s.git(&["ls-tree", "--name-only", "develop"]).contains("unfinished.txt"));
}

#[test]
fn without_a_branch_a_group_does_not_land() {
    let s = landing_group("land_group_no_branch", "true", true);
    s.file("alone", "");
    land_groups(&s);
    let before = s.git(&["rev-parse", "develop"]);
    let out = s.run(&["run", "--group", "rel", "--no-branch"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(s.git(&["rev-parse", "develop"]), before);
    assert!(!s.root.join("finals").exists());
}

/// `session.tests: later`: правило сессий меняется, а задаче об упавшем прогоне тесты разрешены.
#[test]
fn tests_for_later_change_the_rule_and_the_repair_of_the_full_run_still_runs_them() {
    let s = Stand::new("tests_later");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("final"), "[ -e shop-7.txt ] || exit 7\n").unwrap();
    fs::write(dir.join("config.json"), r#"{"session":{"tests":"later"}}"#).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    let group = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(group.contains("session.tests: later здесь не действует"), "{group}");
    assert!(group.contains("run the test files that cover the code you changed"), "{group}");

    let epic = r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#;
    s.file("tasks.json", &epic.replace(r#""title":"Схема""#, r#""title":"Схема","issue_type":"bug""#));
    let bug = text(&s.run(&["run", "--epic", "shop-5", "--dry-run"]));
    assert!(bug.contains("This task runs tests"), "баг повторяют тестом: {bug}");
    s.file("tasks.json", epic);
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert!(out.status.success(), "{}", text(&out));
    let line = "тесты не запускались: прогон в конце эпика";
    assert!(text(&out).contains(&format!("shop-6: {line}")), "{}", text(&out));
    assert!(!text(&out).contains(&format!("shop-7: {line}")), "эта их запускала: {}", text(&out));
    let calls = s.calls();
    let of = |id: &str| {
        let call = calls.iter().find(|c| c.iter().any(|a| a.contains(&format!("/bdvr-implement {id}"))));
        call.unwrap_or_else(|| panic!("нет запуска {id}: {calls:?}")).join("\n")
    };
    let (first, repair) = (of("shop-6"), of("shop-7"));
    assert!(first.contains("write them, but do not run any") && !first.contains("This task runs tests"), "{first}");
    assert!(repair.contains("This task runs tests"), "{repair}");
}

/// Проект с `session.tests: later`; проверка `shop-6` ждёт второй работы над задачей.
fn postponing(name: &str) -> Stand {
    let s = Stand::new(name);
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("final"), "true\n").unwrap();
    fs::write(dir.join("config.json"), r#"{"session":{"tests":"later"}}"#).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple","group:rel"],"parent":"shop-5"}]"#,
    );
    s.file("check.sh", "[ \"$(grep -c shop-6 shop-6.txt)\" -ge 2 ] || { echo мало; exit 1; }\n");
    let script = s.root.join("check.sh");
    let add =
        s.run(&["accept", "add", "shop-6", "--name", "price", "--what", "цена", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    s
}

#[test]
fn acceptance_at_the_end_of_the_epic_opens_its_task_again() {
    let s = postponing("accept_later");
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    let mut from = 0;
    for line in [
        "shop-6: приёмка отложена до конца эпика, проверок: 1",
        "приёмка эпика: прошло 0 из 1",
        "shop-6: открыта снова: не прошла приёмка в конце эпика",
        "shop-6: приёмка отложена до конца эпика, проверок: 1",
        "приёмка эпика: прошло 1 из 1",
        "shop-5: проверен целиком и закрыт",
    ] {
        from += said[from..].find(line).unwrap_or_else(|| panic!("нет «{line}» дальше по ленте: {said}")) + line.len();
    }
    assert!(!said.contains("заведена"), "новой задачи нет: {said}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    let (told, opened) = (written.find("Не работает:").unwrap(), written.find("reopen shop-6").unwrap());
    assert!(told < opened && written[told..opened].contains("цена\nмало"), "{written}");
    let calls = s.calls();
    let own: Vec<String> =
        calls.iter().map(|c| c.join("\n")).filter(|c| c.contains("/bdvr-implement shop-6")).collect();
    assert_eq!(own.len(), 2);
    assert!(!own[0].contains("This task runs tests") && own[1].contains("This task runs tests"), "{own:?}");
}

#[test]
fn acceptance_of_a_group_is_not_postponed() {
    let s = postponing("accept_group");
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("приёмка: прошло 0 из 1") && said.contains("приёмка: прошло 1 из 1"), "{said}");
    assert!(!said.contains("отложена") && !said.contains("прогон в конце эпика"), "{said}");
}

/// Цель очереди — одна задача: она и есть «эпик», и влитая закрытой остаётся до конца.
#[test]
fn a_single_task_target_is_not_reopened_for_the_full_run() {
    let s = Stand::new("single");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("final"), "true\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    let epic = r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"},
{"id":"shop-8","status":"open","title":"Другая","labels":["complexity:simple"],"parent":"shop-5"}]"#;
    s.file("tasks.json", epic);
    let out = s.run(&["run", "--epic", "shop-6"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("shop-6: проверен целиком и закрыт"), "{}", text(&out));
    let written = fs::read_to_string(s.root.join("written")).unwrap_or_default();
    assert!(!written.contains("reopen"), "{written}");
    let calls = fs::read_to_string(s.root.join("calls")).unwrap();
    assert_eq!(calls.lines().filter(|l| *l == "--").count(), 1, "одна сессия: {calls}");
}

#[test]
fn killed_queue_goes_on_without_a_second_session() {
    let s = Stand::new("killed");
    s.file("lazy", "");
    s.file("looked", ""); // ревью дефектов не найдёт
    let mut queue = s.command(&["run", "--group", "rel", "--parallel", "2"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    queue.kill().unwrap(); // kill -9: попрощаться с доской он не успеет
    queue.wait().unwrap();
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    assert!(text(&s.run(&["status"])).contains("никто не ведёт"));

    let out = s.run(&["resume", "--detach"]);
    assert!(text(&out).contains("идёт в фоне"), "{}", text(&out));
    // Без первого слова в ленте `--detach` молча ждал бы весь свой срок.
    s.until(&["log"], "очередь продолжена");
    assert!(text(&s.run(&["run", "--group", "rel"])).contains("уже ведёт другой"));
    assert!(text(&s.run(&["drop", "1"])).contains("передано очереди"));
    s.until(&["log", "1"], "осталась в очереди");
    assert_eq!(s.calls().len(), 1, "вторая сессия той же задачи не нужна");
    s.run(&["pause"]);
    s.until(&["status"], "вы поставили её на паузу");

    // Задача закрылась, пока очередь стояла: дальше идёт следующая.
    fs::remove_file(s.root.join("lazy")).unwrap();
    s.file("agents.json", "[]");
    s.file(
        "tasks.json",
        &fs::read_to_string(s.root.join("tasks.json"))
            .unwrap()
            .replace(r#""shop-1","status":"open""#, r#""shop-1","status":"closed""#),
    );
    let out = s.run(&["resume"]);
    assert!(text(&out).contains("передано очереди"), "на паузе она жива и ждёт: {}", text(&out));
    s.until(&["log"], "всё сделано");
    s.until(&["status"], "очереди нет");
    assert_eq!(s.calls().len(), 2);
    let spend = text(&s.run(&["spend"]));
    assert!(spend.contains("сессий 4") && spend.contains("$2,28\n"), "{spend}");
}

#[test]
fn resume_gives_the_running_queue_the_new_call_command() {
    let s = Stand::new("tell_resume");
    s.file("lazy", "");
    fs::create_dir_all(s.root.join("home/bin")).unwrap();
    std::os::unix::fs::symlink(script("tell", TELL), s.root.join("home/bin/tell")).unwrap();
    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["status"], "сессия sshop-1");
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"queue":{"call_command":"~/bin/tell"}}"#);
    assert!(text(&s.run(&["resume"])).contains("передано очереди"));
    // Повод позвать без новой задачи: сессия кончила вопросом. О диалоге очередь зовёт через минуту,
    // и тест простоял бы её зря.
    s.file("asked", "");
    s.file("agents.json", "[]");
    let since = Instant::now();
    while !s.root.join("told").exists() {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(200));
    }
    s.run(&["stop"]);
}

/// `make install` во время фоновой очереди: она идёт дальше, а после паузы выходит — иначе
/// `resume` ушёл бы тому же старому процессу.
#[test]
fn replaced_program_is_named_and_a_paused_queue_leaves_for_the_new_one() {
    let s = Stand::new("replaced");
    s.file("lazy", "");
    let program = s.root.join("bdvr-old");
    fs::copy(env!("CARGO_BIN_EXE_bdvr"), &program).unwrap();
    let mut run = Command::new(&program);
    let like = s.command(&["run", "--group", "rel", "--detach"]);
    run.args(like.get_args()).current_dir(like.get_current_dir().unwrap()).env_clear();
    run.envs(like.get_envs().filter_map(|(k, v)| Some((k, v?))));
    let out = run.output().unwrap();
    assert!(text(&out).contains("идёт в фоне"), "{}", text(&out));
    s.until(&["status"], "сессия sshop-1");
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    let status = |s: &Stand| (text(&s.run(&["status"])), text(&s.run(&["status", "--json"])));
    let (said, json) = status(&s);
    assert!(!said.contains("прежней версии") && json.contains("\"outdated\": false"), "{said}{json}");

    let file = fs::File::options().write(true).open(&program).unwrap();
    file.set_modified(std::time::SystemTime::now() + Duration::from_secs(60)).unwrap();
    let (said, json) = status(&s);
    let line = "на прежней версии bdvr. Перейти: bdvr pause, дождаться начатых, bdvr resume";
    assert!(said.contains(line) && json.contains("\"outdated\": true"), "{said}{json}");

    s.run(&["pause"]);
    s.until(&["status"], "вы поставили её на паузу");
    assert!(!status(&s).0.contains("никто не ведёт"), "начатая задача ещё идёт");
    // Задача сделана мимо очереди: начатых не осталось.
    s.file("agents.json", "[]");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &tasks.replace(r#""shop-1","status":"open""#, r#""shop-1","status":"closed""#));
    s.until(&["status"], "очередь стоит");
    s.until(&["log"], "программу заменили, очередь вышла");
    let (said, json) = status(&s);
    assert!(!said.contains("прежней версии") && json.contains("\"outdated\": false"), "{said}{json}");
    s.run(&["stop"]);
}

/// Случай bdvr-weq.1: READY прозвучало, когда очередь уже забыли и начали новую.
#[test]
fn new_queue_merges_the_work_of_a_session_of_the_stopped_one() {
    let s = Stand::new("former");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    s.file("looked", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    let agents = r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#;
    s.file("agents.json", agents);
    assert!(s.run(&["stop"]).status.success());
    queue.wait().unwrap();
    let calls = s.calls().len();

    let mut queue = s.command(&["run", "--group", "rel", "--pace"]).spawn().unwrap();
    s.until(&["log"], "уже работает сессия sshop-1");
    let copy = s.root.join("project/.claude/worktrees/shop-1");
    fs::write(copy.join("a.txt"), "a\n").unwrap();
    for args in [&["add", "-A"][..], &["commit", "-qm", "shop-1"]] {
        assert!(Command::new("git").current_dir(&copy).args(args).status().unwrap().success());
    }
    let journal = s.root.join("home/.claude/projects/p/sshop-1-full.jsonl");
    let said = fs::read_to_string(&journal).unwrap();
    let last = said.lines().last().unwrap().replace("shop-1\"", "shop-1\\nREADY\"");
    assert!(last.contains("READY"), "{last}");
    fs::write(&journal, format!("{said}{last}\n")).unwrap();
    s.file("agents.json", &agents.replace("working", "done"));
    assert!(queue.wait().unwrap().success());
    let log = text(&s.run(&["log"]));
    assert!(log.contains("прежней очереди сдала работу") && log.contains("влита в"), "{log}");
    assert_eq!(s.calls().len(), calls, "новая сессия не нужна: {log}");
}

#[test]
fn a_copy_left_by_a_killed_queue_after_closing_is_tidied() {
    let s = Stand::new("left_copy");
    s.file("lazy", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    queue.kill().unwrap();
    queue.wait().unwrap();
    // Как после kill -9 между `bd close` и уборкой: работа влита, задача закрыта, копия на месте.
    let copy = s.root.join("project/.claude/worktrees/shop-1");
    let git = |args: &[&str]| {
        let out = Command::new("git").current_dir(&copy).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
    };
    fs::write(copy.join("shop-1.txt"), "shop-1\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "shop-1"]);
    s.git(&["branch", "-f", "rel-integration", "shop-1"]);
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &tasks.replace(r#""shop-1","status":"open""#, r#""shop-1","status":"closed""#));
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"done"}]"#);
    fs::remove_file(s.root.join("lazy")).unwrap();

    let out = s.run(&["resume"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!copy.exists() && !s.git(&["branch"]).contains("shop-1"), "{}", s.git(&["worktree", "list"]));
    assert!(text(&s.run(&["log", "1"])).contains("осталась после перерыва: убрана"));
}

#[test]
fn failed_launch_stops_the_queue_and_resume_goes_on() {
    let s = Stand::new("failed_launch");
    s.file("broken", "");
    s.run(&["config"]); // эта очередь кончается раньше, чем ответит `/usage`
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    assert!(text(&out).contains("Workspace not trusted"), "{}", text(&out));
    let status = text(&s.run(&["status"]));
    assert!(status.contains("bdvr retry shop-1") && status.contains("лимит «неделя»: 20% потрачено"), "{status}");
    let sub = s.root.join("project/sub");
    fs::create_dir_all(&sub).unwrap();
    let inner = text(&s.command(&["status"]).current_dir(&sub).output().unwrap());
    assert!(inner.contains("bdvr retry shop-1"), "из подпапки та же очередь: {inner}");
    let answer = s.run(&["answer", "1", "синий"]);
    assert!(!answer.status.success() && text(&answer).contains("ни о чём не спрашивает"), "{}", text(&answer));
    let checks = s.run(&["retry", "1", "--checks"]);
    assert!(!checks.status.success() && text(&checks).contains("проверять нечего"), "{}", text(&checks));
    assert!(text(&s.run(&["retry", "1"])).contains("записано; очередь стоит"));
    let again = s.run(&["run", "--group", "rel"]);
    assert!(text(&again).contains("очередь уже есть"), "{}", text(&again));
    fs::remove_file(s.root.join("broken")).unwrap();
    assert_eq!(s.run(&["resume"]).status.code(), Some(0));
}

#[test]
fn does_not_start_beside_a_session_of_the_task() {
    let s = Stand::new("beside");
    s.file("agents.json", r#"[{"id":"x1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "уже работает сессия x1");
    let stop = s.run(&["stop"]);
    assert!(stop.status.success() && text(&stop).contains("очередь забыта"), "{}", text(&stop));
    assert!(queue.wait().unwrap().success());
    assert!(text(&s.run(&["status"])).contains("очереди нет") && s.calls().is_empty());
}

#[test]
fn session_and_check_get_only_the_listed_variables() {
    let s = Stand::new("environment");
    s.file("project/.bdv/env", "STAND\n# для сборки\nCARGO_HOME\n");
    s.file("project/.bdv/check", "env | cut -d= -f1 > \"$STAND/check-env\"\n");
    s.git(&["add", ".bdv/env", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    // Незакоммиченная строка ничего не добавляет: её могла вписать сама сессия.
    s.file("project/.bdv/env", "STAND\nCARGO_HOME\nGITHUB_TOKEN\n");
    let passed = ["ANTHROPIC_API_KEY", "CLAUDE_CODE_X", "DOCKER_HOST", "BEADS_DIR", "LC_CTYPE", "CARGO_HOME"];
    let kept = ["GITHUB_TOKEN", "AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "ANTHROPIC_DEFAULT_OPUS_MODEL"];
    let with = |args: &[&str]| {
        let mut c = s.command(args);
        for name in passed.iter().chain(&kept) {
            c.env(name, "s3cret-value");
        }
        c.env("BEADS_DIR", s.root.join("project/.beads"));
        c.output().unwrap()
    };
    let dry = text(&with(&["run", "--group", "rel", "--dry-run"]));
    let line = dry.lines().find(|l| l.starts_with("bdvr передаёт сессии: ")).expect("имена в --dry-run");
    let names: Vec<&str> = line.split_once(": ").unwrap().1.split(", ").collect();
    for name in passed.iter().chain(&["PATH", "HOME", "CLAUDE_CODE_DISABLE_AUTO_MEMORY"]) {
        assert!(names.contains(name), "{name}: {line}");
    }
    for name in kept {
        assert!(!names.contains(&name), "{name}: {line}");
    }
    assert!(!dry.contains("s3cret-value"), "значения не печатаются: {dry}");
    // Окружение запуска до фоновой сессии не доходит: его ей даёт служба Claude Code. Доходят
    // настройки, и лишнее в них перекрыто пустым.
    let settings = dry.lines().skip_while(|l| l.trim() != "--settings").nth(1).unwrap();
    for name in kept {
        assert!(settings.contains(&format!(r#""{name}":"""#)), "{name}: {settings}");
    }
    assert!(settings.contains(r#""CLAUDE_CODE_DISABLE_AUTO_MEMORY":"1""#), "{settings}");
    assert!(!settings.contains(r#""DOCKER_HOST""#) && !settings.contains(r#""CARGO_HOME""#), "{settings}");

    // Проект на beads: иначе setup завёл бы своё хранилище.
    fs::create_dir_all(s.root.join("project/.beads")).unwrap();
    let setup = text(&with(&["setup"]));
    let line = setup.lines().find(|l| l.contains("не получат переменных: ")).expect("что не дойдёт");
    for name in kept {
        assert!(line.contains(name), "{name}: {line}");
    }
    assert!(!line.contains("CARGO_HOME") && !setup.contains("s3cret-value"), "{setup}");

    let out = with(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    // Значение имени из `.bdv/env` есть только в настройках: у службы такой переменной может не быть.
    let settings = fs::read_to_string(s.root.join("session-settings")).unwrap();
    assert!(settings.contains(r#""CARGO_HOME":"s3cret-value""#), "{settings}");
    assert_eq!(fs::read_to_string(s.root.join("settings-mode")).unwrap().trim(), "-rw-------");
    let args = fs::read_to_string(s.root.join("calls")).unwrap();
    assert!(!args.contains("s3cret-value"), "аргументы видны в ps: {args}");
    for file in ["session-env", "check-env"] {
        let got = fs::read_to_string(s.root.join(file)).unwrap();
        for name in passed {
            assert!(got.lines().any(|l| l == name), "{file}: нет {name}\n{got}");
        }
        for name in kept {
            assert!(!got.lines().any(|l| l == name), "{file}: дошла {name}");
        }
    }
}

#[test]
fn unrated_task_goes_as_a_medium_one() {
    let s = Stand::new("unrated");
    s.file("mute", "");
    s.file("looked", ""); // ревью дефектов не найдёт
    let mut run = s.command(&["run", "--group", "rel"]);
    let out = run.env("ANTHROPIC_DEFAULT_SONNET_MODEL", "claude-sonnet-4-6").output().unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("пойдут как обычные"), "{}", text(&out));
    let swapped = fs::read_to_string(s.root.join("swapped")).unwrap_or_default();
    assert!(swapped.is_empty(), "подмена модели или память аккаунта дошли до сессий:\n{swapped}");
    let calls = s.calls();
    // Продолжение сессии модель не называет: она остаётся прежней.
    let launches = calls.iter().filter(|c| c.iter().any(|a| a == "-n"));
    let models: Vec<_> =
        launches.map(|c| c.iter().skip_while(|a| *a != "--model").nth(1).cloned().unwrap_or_default()).collect();
    assert!(models.iter().all(|m| m == "sonnet"), "{models:?}");
}

#[test]
fn two_places_are_rated_once() {
    let s = Stand::new("two_places");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"]}]"#,
    );
    let out = s.run(&["run", "--group", "rel", "--parallel", "2"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(text(&out).matches("задачи оценены").count(), 1, "{}", text(&out));
    assert!(!text(&out).contains("метку") && !text(&out).contains("оценка сложности"), "{}", text(&out));
    let calls = s.calls();
    assert!(calls.iter().any(|c| c.join(" ").contains("/bdvr-implement shop-2") && c.join(" ").contains("--model")));
}

#[test]
fn a_task_merged_but_not_closed_is_closed_without_a_session() {
    for again in ["resume", "run"] {
        let s = Stand::new(&format!("landed_{again}"));
        s.file("looked", ""); // ревью дефектов не найдёт
        s.file("hang", "");
        let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
        // Работа уже в общей ветке, а `bd close` ещё не ответил.
        let since = Instant::now();
        while !s.root.join("closing").exists() {
            assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
            thread::sleep(Duration::from_millis(100));
        }
        s.file("report.json", r#"{"status":"ready","why":["схема"],"not_verified":[]}"#);
        let mut report = s.command(&["report", "shop-1"]);
        report.current_dir(s.root.join("project/.claude/worktrees/shop-1"));
        let handed = report.stdin(fs::File::open(s.root.join("report.json")).unwrap()).output().unwrap();
        assert!(handed.status.success(), "{}", text(&handed));
        queue.kill().unwrap(); // kill -9
        queue.wait().unwrap();
        let merged = s.git(&["rev-parse", "rel-integration"]);
        assert_eq!(s.git(&["rev-parse", "shop-1"]), merged);
        fs::remove_file(s.root.join("calls")).unwrap();
        let board = || Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
        let key = revert::note("shop-1");
        let spans = board().note::<Vec<Span>>(&key).unwrap().unwrap();
        assert!(spans.len() == 1 && spans[0].to == merged.trim(), "{spans:?}");
        if again == "run" {
            assert!(s.run(&["stop"]).status.success());
        } else {
            // Убитая ещё раньше записать слияние не успела бы.
            board().put(&key, &Vec::<Span>::new()).unwrap();
            for name in ["touched", "commits", "checks"] {
                fs::remove_file(board().checks("shop-1").join(name)).unwrap();
            }
        }

        let args: &[&str] = if again == "run" { &["run", "--group", "rel"] } else { &["resume"] };
        let out = s.run(args);
        assert!(out.status.success(), "{}", text(&out));
        let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks.contains(r#""shop-1","status":"closed""#), "{tasks}");
        // Сессия была только у следующей задачи.
        let calls = s.calls();
        assert!(calls.len() == 1 && calls[0].iter().any(|a| a.ends_with("shop-2")), "{calls:?}");
        let history = s.git(&["log", "--format=%H %s", "rel-integration"]);
        assert_eq!(history.lines().filter(|l| l.ends_with(" shop-1")).count(), 1, "{history}");
        assert!(!s.root.join("project/.claude/worktrees/shop-1").exists(), "{history}");
        assert!(!s.git(&["branch"]).contains("shop-1"), "{}", s.git(&["branch"]));
        let log = text(&s.run(&["log", "1"]));
        for line in ["уже влита: закрываю", "сделана", "записка дописана: shop-2"]
        {
            assert_eq!(log.matches(line).count(), 1, "{line}: {log}");
        }
        assert_eq!(board().note::<Vec<Span>>(&key).unwrap(), Some(spans), "{again}: без записи её не откатить");
        assert_eq!(board().touched("shop-1"), ["shop-1.txt"], "{again}");
        let commits = board().landed_lines("shop-1", "commits");
        assert!(commits.len() == 1 && commits[0].ends_with(" shop-1"), "{again}: {commits:?}");
        let shown = text(&s.run(&["log", "shop-1"]));
        assert!(shown.contains("## Checks"), "{again}: итог проверок пропал: {shown}");
    }
}

/// Всё, что очередь помнила о прежней работе, уходит вместе с ней: иначе открытую заново задачу
/// сверяли бы со старыми отпечатками.
#[test]
fn a_task_closed_at_start_is_reopened_as_new_work() {
    let s = Stand::new("landed_reopened");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("risky", "");
    s.file("looked", "");
    s.file("hang", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    let since = Instant::now();
    while !s.root.join("closing").exists() {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(100));
    }
    queue.kill().unwrap(); // kill -9
    queue.wait().unwrap();
    assert!(s.run(&["stop"]).status.success());
    // База занята одно мгновение — это не повод платить за сессию.
    s.file("busy", "");
    fs::remove_file(s.root.join("calls")).unwrap();
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(s.calls().is_empty(), "{out}");

    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &tasks.replace(r#""status":"closed""#, r#""status":"open""#));
    s.file("check.sh", "test -e never-there || exit 1\n");
    let script = s.root.join("check.sh");
    let add = s.run(&["accept", "add", "shop-1", "--what", "новое", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("приёмка: прошло"), "{out}");
    assert!(!out.contains("проверка изменена"), "{out}");
}

#[test]
fn a_branch_without_own_commits_or_with_unmerged_ones_goes_the_usual_way() {
    for extra in [false, true] {
        let s = Stand::new(&format!("not_landed_{extra}"));
        s.file("lazy", "");
        let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
        s.until(&["status"], "сессия sshop-1");
        queue.kill().unwrap();
        queue.wait().unwrap();
        if extra {
            let copy = s.root.join("project/.claude/worktrees/shop-1");
            let commit = |name: &str| {
                fs::write(copy.join(name), name).unwrap();
                for args in [&["add", "-A"][..], &["commit", "-qm", name]] {
                    assert!(Command::new("git").current_dir(&copy).args(args).status().unwrap().success());
                }
            };
            commit("a");
            s.git(&["branch", "-f", "rel-integration", "shop-1"]);
            commit("b");
        } else {
            // Общая ветка ушла вперёд, а задача подтянула её и ничего своего не сделала.
            s.git(&["commit", "-q", "--allow-empty", "-m", "сосед"]);
            s.git(&["branch", "-f", "rel-integration", "HEAD"]);
            s.git(&["-C", ".claude/worktrees/shop-1", "merge", "-q", "rel-integration"]);
        }
        s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
        assert!(s.run(&["resume", "--detach"]).status.success());
        s.until(&["log"], "очередь продолжена");
        assert!(s.run(&["pause"]).status.success());
        s.until(&["status"], "вы поставили её на паузу");
        let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks.contains(r#""shop-1","status":"open""#), "{tasks}");
        assert!(!text(&s.run(&["log"])).contains("уже влита"));
        s.run(&["stop"]);
    }
}

#[test]
fn stop_waits_for_the_check_that_merges() {
    let s = Stand::new("stop_mid_check");
    // Сданная сессия ещё с процессом: уборка её сама не тронет.
    s.file("slow", "");
    held_check(&s);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "проверяю и вливаю");
    let stop = s.command(&["stop"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    s.until(&["log"], "жду конца проверки shop-1");
    s.file("go", "");
    let stop = stop.wait_with_output().unwrap();
    assert!(stop.status.success(), "{}", text(&stop));
    assert!(queue.wait().unwrap().success());
    let log = text(&s.run(&["log"]));
    assert!(log.contains("жду конца проверки shop-1") && log.contains("shop-1: влита"), "{log}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(tasks.contains(r#""shop-1","status":"closed""#), "влитая работа не осталась в открытой задаче: {tasks}");
    counted(&s);
}

/// Задача, влитая уже после `stop` или сигнала, входит в итог забытой очереди.
fn counted(s: &Stand) {
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let past = digest::past(&board).expect("итог очереди");
    assert_eq!((past.tasks, past.first_try), (1, 1), "{past:?}");
    assert!(past.into.is_some(), "{past:?}");
    let stops = fs::read_to_string(s.root.join("stops")).unwrap_or_default();
    assert!(stops.lines().any(|l| l == "sshop-1"), "сессия влитой задачи осталась жить: {stops}");
}

/// Стенд с проверкой проекта, рядом с которой идёт проверка безопасности. После проверки проекта она
/// делает `then`: срок от своего начала медленная машина не выдержит. Не дождалась за две минуты — идёт
/// дальше сама: очередь ждёт её, вместо того чтобы проверять.
fn guarded(name: &str, then: &str) -> Stand {
    let s = Stand::new(name);
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    let (over, ran) = (s.root.join("guard-over"), s.root.join("ran"));
    let when = format!("[ -e '{}' ] && echo после || echo рядом", over.display());
    let check = format!("{{ {when}; }} >> '{}' # BDV_INTO: ответ не запоминают\n", ran.display());
    fs::write(dir.join("check"), check).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    let wait = waits(&ran, 120);
    s.file("security_reminder_hook.py", &format!("{wait}; {then}; touch '{}'\n", over.display()));
    s
}

/// Команда shell, которая ждёт файл `gate`, но не дольше `secs` секунд.
fn waits(gate: &Path, secs: u64) -> String {
    let steps = secs * 5;
    format!("n=0; until [ -e '{}' ] || [ $n = {steps} ]; do sleep 0.2; n=$((n + 1)); done", gate.display())
}

/// Проверка проекта, которая идёт, пока тест не создаст файл `go`. Со «sleep 3» она на занятой машине кончалась
/// раньше, чем очередь слышала остановку.
fn held_check(s: &Stand) {
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("check"), format!("{}\n", waits(&s.root.join("go"), HANG.as_secs()))).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
}

#[test]
fn project_check_runs_beside_the_security_review_and_the_merge_waits_for_it() {
    let s = guarded("guard_beside", "sleep 3");
    s.file("looked", "");
    let out = s.run(&["run", "shop-1"]);
    let log = text(&s.run(&["log"]));
    assert!(out.status.success(), "{}{log}", text(&out));
    assert_eq!(fs::read_to_string(s.root.join("ran")).unwrap(), "рядом\n", "{log}");
    let at = |file: &str| fs::metadata(s.root.join(file)).unwrap().modified().unwrap();
    let merged = at("project/.git/refs/heads/run-shop-1-integration");
    assert!(merged >= at("guard-over"), "слияние дождалось: {log}");
    assert!(log.contains("жду проверку безопасности") && log.contains("не дожидаясь проверки безопасности"), "{log}");
}

#[test]
fn stop_does_not_wait_for_a_merge_nobody_allowed() {
    // Проверка безопасности не кончается, пока тест её не отпустит; забытая — через 4 минуты, раньше, чем
    // очередь сама перестанет её ждать.
    let release = Path::new(env!("CARGO_TARGET_TMPDIR")).join("guard_stop/release");
    let s = guarded("guard_stop", &waits(&release, 240));
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "не дожидаясь проверки безопасности");
    assert!(s.run(&["stop"]).status.success());
    assert!(queue.wait().unwrap().success());
    assert!(!s.root.join("guard-over").exists(), "очередь вышла, не дождавшись проверки безопасности");
    s.file("release", "");
    let log = text(&s.run(&["log"]));
    assert!(!log.contains("shop-1: влита"), "{log}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(!tasks.contains(r#""shop-1","status":"closed""#), "{tasks}");
}

#[test]
fn killed_queue_finishes_its_check_and_stays() {
    ends_after_its_check("term_mid_check", &["-TERM"]);
}

/// zsh на закрытие терминала шлёт свой сигнал вслед за системным: это не просьба выйти сразу.
#[test]
fn a_queue_whose_terminal_was_closed_finishes_its_check() {
    ends_after_its_check("hup_mid_check", &["-HUP", "-HUP"]);
}

fn ends_after_its_check(name: &str, signals: &[&str]) {
    let s = Stand::new(name);
    s.file("slow", "");
    held_check(&s);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "проверяю и вливаю");
    for signal in signals {
        Command::new("kill").arg(signal).arg(queue.id().to_string()).status().unwrap();
    }
    s.until(&["log"], "жду конца проверки shop-1");
    s.file("go", "");
    assert_eq!(queue.wait().unwrap().code(), Some(130));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("жду конца проверки shop-1") && log.contains("shop-1: влита"), "{log}");
    assert!(!text(&s.run(&["status"])).contains("очереди нет"), "очередь не забыта: её продолжат resume");
    assert!(s.run(&["stop"]).status.success());
    counted(&s);
}

#[test]
fn a_put_off_epic_is_named_instead_of_silence() {
    let s = Stand::new("put_off");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"deferred","title":"Оплата","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","parent":"shop-5"},
{"id":"shop-1","status":"open","title":"Сейчас"},
{"id":"shop-2","status":"open","title":"Потом","dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]}]"#,
    );
    let next = text(&s.run(&["next", "--epic", "shop-5"]));
    assert!(next.contains("shop-5: отложена") && next.contains("bd undefer shop-5"), "{next}");
    assert!(next.contains("‖ shop-6  Схема  — лежит в отложенном shop-5"), "{next}");
    let run = s.run(&["run", "--epic", "shop-5"]);
    assert!(!run.status.success() && text(&run).contains("bd undefer shop-5"), "{}", text(&run));
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file(
        "tasks.json",
        &tasks.replace(r#""title":"Схема","parent""#, r#""title":"Схема","labels":["group:pay"],"parent""#),
    );
    let group = text(&s.run(&["next", "--group", "pay"]));
    assert!(group.contains("‖ shop-6  Схема  — лежит в отложенном shop-5"), "и по группе причина видна: {group}");
    assert!(s.calls().is_empty());
    let all = text(&s.run(&["next", "--all"]));
    assert!(all.contains("⊘ shop-2  Потом  — ждёт shop-1"), "{all}");
    let one = text(&s.run(&["run", "--epic", "shop-1", "--dry-run"]));
    assert!(one.contains("/bdvr-implement shop-1"), "одну задачу тоже можно запустить: {one}");
}

#[test]
fn effort_follows_the_complexity_unless_named() {
    let s = Stand::new("effort");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file(
        "tasks.json",
        &tasks.replace(r#""labels":["group:rel"]},"#, r#""labels":["group:rel","complexity:simple"]},"#),
    );
    let dry = |extra: &[&str]| text(&s.run(&[&["run", "--group", "rel", "--dry-run"][..], extra].concat()));
    assert!(dry(&[]).contains("  --effort\n  low\n"), "простой — низкий");
    assert!(dry(&["--effort", "high"]).contains("  --effort\n  high\n"));
    assert!(!s.run(&["run", "--group", "rel", "--effort", "huge"]).status.success());
}

#[test]
fn models_and_the_rating_come_from_the_settings() {
    let s = Stand::new("picks");
    let config = r#"{"models":{"medium":"claude-sonnet-9-1"},"effort":{"medium":"high"},
        "advisor":{"medium":"fable"},"rate":{"enabled":false}}"#;
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", config);
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    let note = "(без метки сложности, оценка выключена: как средняя)";
    let line = format!("shop-2: модель claude-sonnet-9-1, усилие high, советник fable {note}\n");
    assert!(dry.contains(&line), "{dry}");
    for flag in ["--model\n  claude-sonnet-9-1", "--effort\n  high", "--advisor\n  fable"] {
        assert!(dry.contains(&format!("  {flag}\n")), "{flag}: {dry}");
    }
    let one = text(&s.run(&["run", "--group", "rel", "--dry-run", "--model", "account"]));
    assert!(one.contains("shop-2: модель аккаунта, ") && !one.contains("  --model\n"), "{one}");

    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let calls = s.calls();
    assert!(calls.iter().all(|c| !c.iter().any(|a| a == "--json-schema" && c.contains(&"sonnet".into()))));
    assert!(!text(&s.run(&["log"])).contains("задачи оценены"));
    let launch = calls.iter().find(|c| c.iter().any(|a| a == "--bg")).unwrap();
    assert!(launch.windows(2).any(|w| w == ["--model", "claude-sonnet-9-1"]), "{launch:?}");
}

#[test]
fn advisor_goes_to_medium_tasks_is_counted_and_survives_resume() {
    let s = Stand::new("advisor");
    s.file("risky", "");
    s.file("looked", ""); // ревью дефектов не найдёт
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "opus", "--model", "sonnet"]));
    assert!(dry.contains("  --advisor\n  opus\n"), "{dry}");
    assert!(dry.contains("shop-2: модель sonnet, усилие — после оценки сложности, советник opus\n"), "{dry}");
    let same = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "opus", "--model", "opus"]));
    assert!(
        !same.contains("--advisor")
            && same.contains("shop-2: модель opus, усилие — после оценки сложности, без советника"),
        "{same}"
    );
    let unrated = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "auto"]));
    assert!(unrated.contains("советник — после оценки сложности"), "{unrated}");
    let plain = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(!plain.contains("  --advisor\n") && plain.contains("без советника"), "без флага — off: {plain}");
    // Уровень задач без метки ещё не известен: не обещаем ни советника, ни его отсутствия.
    for extra in [&["--advisor", "auto", "--model", "sonnet"][..], &["--advisor", "opus"]] {
        let dry = text(&s.run(&[&["run", "--group", "rel", "--dry-run"][..], extra].concat()));
        assert!(dry.contains("советник — после оценки сложности"), "{extra:?}: {dry}");
        assert!(!dry.contains("  --advisor\n"), "{extra:?}: {dry}");
    }
    let never = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "auto", "--model", "opus"]));
    assert!(
        never.contains("shop-2: модель opus, усилие — после оценки сложности, без советника"),
        "при любой оценке: {never}"
    );

    let out = s.run(&["run", "--group", "rel", "--advisor", "auto", "--ask"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    let more = s.run(&["resume"]);
    assert_eq!(more.status.code(), Some(0), "{}", text(&more));
    let advised = |id: &str| {
        let call = s.calls().into_iter().find(|c| c.contains(&format!("/bdvr-implement {id}"))).unwrap();
        call.windows(2).any(|w| w == ["--advisor", "opus"])
    };
    assert!(!advised("shop-1") && advised("shop-2"), "простой — без советника, средней — opus");
    let log = text(&s.run(&["log"]));
    assert!(log.contains("советник 99 тыс. ($0,54)"), "{log}");
    let spend = text(&s.run(&["spend", "shop-2"]));
    assert!(spend.contains("советник: 1 вызов, вход 90 тыс., ответ 9 тыс."), "{spend}");
}

#[test]
fn a_claude_without_the_advisor_runs_the_queue_without_it() {
    let s = Stand::new("advisor_old");
    s.file("old", "");
    let out = s.run(&["run", "--group", "rel", "--advisor", "opus", "--model", "sonnet"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(s.calls().iter().all(|c| !c.iter().any(|a| a == "--advisor")));
    let log = text(&s.run(&["log"]));
    assert_eq!(log.matches("советник не подключён").count(), 1, "{log}");
    assert!(log.contains("unknown option '--advisor'"), "{log}");
    assert_eq!(fs::read_to_string(s.root.join("probes")).unwrap(), "opus\n", "спрашивает один раз");
}

#[test]
fn a_refused_advisor_does_not_take_the_others_away() {
    let s = Stand::new("advisor_one_refused");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel","complexity:medium"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]}]"#,
    );
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file(
        "home/.config/bdvr/config.json",
        r#"{"models":{"simple":"sonnet"},"advisor":{"simple":"haiku","medium":"opus"}}"#,
    );
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let advisor = |id: &str| {
        let call = s.calls().into_iter().find(|c| c.contains(&format!("/bdvr-implement {id}"))).unwrap();
        call.windows(2).find(|w| w[0] == "--advisor").map(|w| w[1].clone())
    };
    assert_eq!((advisor("shop-1"), advisor("shop-2").as_deref()), (None, Some("opus")));
    assert_eq!(text(&out).matches("советник не подключён").count(), 1, "{}", text(&out));
}

#[test]
fn a_spent_budget_outlives_the_queue_process() {
    let s = Stand::new("budget");
    // Рискованную смотрит рецензент за $1.25: его цена тоже входит в расходы.
    s.file("risky", "");
    let out = s.run(&["run", "--group", "rel", "--budget", "1"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    let line = "— новых задач не беру; продолжить: bdvr resume --budget …";
    let status = text(&s.run(&["status"]));
    assert!(status.contains(" из $1.00 ") && status.contains(line), "{status}");
    assert!(text(&s.run(&["log"])).contains(line));

    // Счёт не начинается заново: без нового предела очередь встаёт тут же.
    let again = s.run(&["resume"]);
    assert_eq!(again.status.code(), Some(3), "{}", text(&again));
    let more = s.run(&["resume", "--budget", "100"]);
    assert_eq!(more.status.code(), Some(0), "{}", text(&more));
    assert!(text(&more).contains("shop-2"), "{}", text(&more));
}

#[test]
fn a_running_session_of_an_unpriced_model_keeps_spending_on_the_board() {
    let s = Stand::new("unpriced");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    // Модель не из прайса: по запасной цене каждый такой запрос стоит $2.
    let journal = s.root.join("home/.claude/projects/p/sshop-1-full.jsonl");
    let asks = |id: &str| {
        let was = fs::read_to_string(&journal).unwrap();
        let line = format!(
            r#"{{"type":"assistant","timestamp":"2099-01-01T00:00:00Z","message":{{"id":"{id}","model":"glm-4.6","content":[],"usage":{{"input_tokens":1000000,"output_tokens":0}}}}}}"#
        );
        fs::write(&journal, format!("{was}{line}\n")).unwrap();
    };
    // Пределы расходов считают по доске, поэтому смотрим прямо на неё.
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let grows_to = |micros: u64| {
        asks(&format!("до {micros}"));
        let since = Instant::now();
        loop {
            let spent = board.spent(Timestamp::UNIX_EPOCH).unwrap();
            // Журнал начинается запросом дешёвой модели из прайса: его цена прибавляется к запасной.
            if spent >= micros {
                return spent;
            }
            if since.elapsed() > HANG {
                s.run(&["stop"]);
                panic!("на доске {spent}, а ждали не меньше {micros}");
            }
            thread::sleep(Duration::from_millis(200));
        }
    };
    let first = grows_to(2_000_000);
    grows_to(first + 2_000_000);
    assert!(s.run(&["stop"]).status.success());
    queue.wait().unwrap();
}

/// Проверка первой задачи проходит, только если вторая началась, пока она идёт.
#[test]
fn with_ahead_the_next_task_starts_during_the_check_of_the_first() {
    let s = Stand::new("ahead");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"]}]"#,
    );
    s.file("looked", ""); // ревью дефектов не найдёт
    let check =
        "for n in $(seq 600); do grep -q 'implement shop-2' \"$STAND/calls\" && exit 0; sleep 0.2; done; exit 1\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    assert!(s.run(&["config", "set", "queue.ahead", "да"]).status.success());
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(!said.contains("возвращаю агенту") && s.calls().len() == 2, "{said}");
    for id in ["shop-1", "shop-2"] {
        assert_eq!(s.git(&["show", &format!("rel-integration:{id}.txt")]).trim(), id, "{said}");
    }
}

#[test]
fn next_and_dry_run_name_the_shared_file() {
    let s = Stand::new("shared-file");
    let look = r###""description":"## Where to look\n\n- `src/x.rs`","labels":["group:rel","complexity:simple"]"###;
    let task = |id: &str| format!(r#"{{"id":"{id}","status":"open","title":"т",{look}}}"#);
    s.file("tasks.json", &format!("[{},{}]", task("shop-1"), task("shop-2")));
    let why = "ждёт shop-1: общий файл src/x.rs";
    let next = text(&s.run(&["next", "--group", "rel"]));
    assert!(next.lines().any(|l| l.starts_with("▶ shop-2") && l.contains(why)), "{next}");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run", "--parallel", "2"]));
    assert!(dry.contains(&format!("⊘ shop-2  — {why}")), "{dry}");
    let one = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(!one.contains("общий файл"), "{one}");
    assert!(s.run(&["config", "set", "queue.ahead", "да"]).status.success());
    let ahead = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(ahead.contains(&format!("⊘ shop-2  — {why}")), "{ahead}");
    assert!(s.run(&["config", "unset", "queue.ahead"]).status.success());

    // Взятая очередью задача в beads открыта, но начинать её второй раз нельзя.
    s.file("lazy", "");
    assert!(s.run(&["run", "--group", "rel", "--parallel", "2", "--detach"]).status.success());
    s.until(&["status"], "ждёт shop-2: общий файл с shop-1 — src/x.rs");
    let next = text(&s.run(&["next", "--group", "rel"]));
    assert!(next.contains("⊘ shop-1  т  — уже у очереди") && next.contains("▶ shop-2"), "{next}");
    assert!(s.run(&["stop"]).status.success());
}

#[test]
fn a_task_with_too_many_criteria_is_named_but_still_runs() {
    let s = Stand::new("oversized");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    let criteria = "- [ ] x\\n".repeat(7);
    // Описание — после названия: поддельный bd ищет статус сразу за ID.
    let title = r#""title":"Схема","#;
    s.file("tasks.json", &tasks.replacen(title, &format!(r#"{title}"description":"{criteria}","#), 1));
    let next = text(&s.run(&["next", "--group", "rel"]));
    let mark = "велика для одной сессии: 7 критериев; поделить: bdvr split shop-1";
    assert!(next.lines().any(|l| l.contains("shop-1") && l.ends_with(mark)), "{next}");
    assert!(next.lines().all(|l| !l.contains("shop-2") || !l.contains("велика")), "{next}");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains(&format!("shop-1: {mark}")), "{dry}");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let said = text(&out);
    assert_eq!(said.matches("велики для одной сессии: shop-1 (7 критериев)").count(), 1, "{said}");
    assert!(said.contains("сделано: shop-1, shop-2"), "{said}");
}

#[test]
fn dry_run_starts_nothing() {
    let s = Stand::new("dry");
    let out = s.run(&["run", "--group", "rel", "--dry-run"]);
    assert!(text(&out).contains("/bdvr-implement shop-1"), "{}", text(&out));
    assert!(s.calls().is_empty());
    assert!(
        text(&out)
            .contains("пределы: задача $40 или 20 млн токенов на все её сессии (баг — 3 млн), запуск нет, сутки нет"),
        "{}",
        text(&out)
    );
    let limited = text(&s.run(&["run", "--group", "rel", "--dry-run", "--budget", "10", "--day-budget", "25"]));
    assert!(
        limited
            .contains("пределы: задача $40 или 20 млн токенов на все её сессии (баг — 3 млн), запуск $10, сутки $25"),
        "{limited}"
    );
    assert!(text(&s.run(&["status"])).contains("очереди нет"));
    assert!(text(&s.run(&["next", "--group", "rel"])).contains("▶ shop-1"));
}

#[test]
fn light_start_turns_personal_plugins_off() {
    let s = Stand::new("light");
    let claude = s.root.join("home/.claude");
    fs::write(
        claude.join("settings.json"),
        r#"{"env":{"KEY":"k3y-value"},"enabledPlugins":{"design@m":true,"security-guidance@m":true,"off@m":false}}"#,
    )
    .unwrap();
    let skill = |dir: &Path, name: &str| {
        let dir = dir.join("skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "---\nname: x\n---\n").unwrap();
    };
    for name in ["notes", "deploy", "bdvr-spec"] {
        skill(&claude, name);
    }
    skill(&s.root.join("project/.claude"), "deploy");
    skill(&s.root.join("project/.claude"), "bdvr");
    let out = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    // Наш bdvr для разговора выключен в сессии задачи; свой скилл задачи и скилл проекта остаются.
    assert!(out.contains(r#""skillOverrides":{"bdvr":"off","notes":"off"}"#), "скилл проекта и наш остаются: {out}");
    assert!(
        out.contains(r#""enabledPlugins":{"cc-plugin-easel@builtin":false,"design@m":false}"#)
            && out.contains(r#""Bash(git -C * push *)""#),
        "{out}"
    );
    assert!(out.contains("disableBundledSkills"), "{out}");
    assert!(out.contains("--tools=Bash,Read,Edit,Write,Skill"), "у проекта есть свой скилл: {out}");
    assert!(out.contains(r#""CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS":"1""#), "{out}");
    let base = format!(r#""BEADS_DIR":"{}""#, s.root.join("project/.beads").display());
    assert!(out.contains(&base), "нет {base}: {out}");
    assert!(out.contains(r#""hooks":{"Stop":[{"hooks":[{"#) && out.contains(" hook stop "), "{out}");
    assert!(out.contains(r#""promptCacheTtl":"5m""#), "час кеша сессии задачи не нужен: {out}");
    assert!(!out.contains("k3y-value"));
    assert!(!out.contains("bgIsolation"), "в рабочей копии запрет Claude Code не мешает: {out}");
    let alone = text(&s.run(&["run", "--group", "rel", "--dry-run", "--no-branch", "--prompt", "/nobody {id}"]));
    assert!(alone.contains(r#""worktree":{"bgIsolation":"none"}"#), "иначе сессия не сможет править: {alone}");
    let unknown = text(&s.run(&["run", "--group", "rel", "--dry-run", "--prompt", "/nobody {id}"]));
    assert!(!unknown.contains("GIT_INSTRUCTIONS"), "чужой команде указания о git могут понадобиться: {unknown}");
    assert!(
        unknown.contains(r#""skillOverrides":{"bdvr":"off"}"#),
        "чужой команде может понадобиться любой скилл, кроме нашего для разговора: {unknown}"
    );
    assert!(!unknown.contains("enabledPlugins"), "неизвестно, чья команда: плагины не трогаем: {unknown}");
    assert!(
        !unknown.contains("disableBundledSkills") && unknown.contains("--disallowedTools=Artifact,"),
        "чужой команде может понадобиться любой инструмент: {unknown}"
    );
}

#[test]
fn works_without_bdv() {
    let s = Stand::new("without_bdv");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(!s.root.join("bdv-called").exists(), "старый bdv не нужен ни за чем");
    fs::remove_file(s.root.join("bin/bdv")).unwrap();
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

#[test]
fn does_not_start_without_its_skill() {
    let s = Stand::new("without_skill");
    s.git(&["rm", "-rq", "--cached", ".claude/skills"]);
    s.git(&["commit", "-qm", "без скилла"]);
    let out = s.run(&["run", "--group", "rel"]);
    // В папке он есть, но рабочая копия задачи его не получит.
    assert!(text(&out).contains("bdvr setup --skills и закоммитьте"), "{}", text(&out));
    assert!(s.calls().is_empty() && text(&s.run(&["status"])).contains("очереди нет"));
    // Чужую команду не проверяем: она может быть встроенной.
    let own = s.run(&["run", "--group", "rel", "--prompt", "/nobody {id}"]);
    assert_eq!(own.status.code(), Some(0), "{}", text(&own));
}

#[test]
fn a_skill_copy_that_differs_is_named_and_the_queue_goes_on() {
    let s = Stand::new("drift");
    let copy = s.root.join("project/.claude/skills/bdvr-implement/SKILL.md");
    fs::write(&copy, "текст прошлой версии").unwrap();
    s.git(&["commit", "-qam", "свой скилл"]);
    let line = "скилл bdvr-implement отличается от вшитого в программу";
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains(line), "проверка без запуска: {dry}");
    assert!(s.calls().is_empty(), "dry-run ничего не запускает");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(text(&out).contains(line), "{}", text(&out));
    assert_eq!(out.status.code(), Some(0), "очередь продолжает работу: {}", text(&out));
    assert!(!s.calls().is_empty(), "сессия запущена");
    // Своя команда без скилла bdvr — сверки нет.
    let own = s.run(&["run", "--group", "rel", "--prompt", "/nobody {id}"]);
    assert!(!text(&own).contains("отличается от вшитого"), "{}", text(&own));
}

#[test]
fn skills_go_into_the_project_and_a_shared_copy_is_named_but_not_touched() {
    let s = Stand::new("project_skills");
    let shared = s.root.join("home/.claude/skills/bdvr-implement");
    let out = text(&s.run(&["setup", "--skills"]));
    assert!(out.contains("поставлены в .claude/skills") && out.contains("закоммитьте"), "{out}");
    assert!(s.root.join("project/.claude/skills/bdvr/SKILL.md").exists() && !shared.exists(), "{out}");
    fs::create_dir_all(&shared).unwrap();
    fs::write(shared.join("SKILL.md"), "старое").unwrap();
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("берётся из общей папки, а не из проекта"), "{dry}");
    let out = text(&s.run(&["setup", "--skills"]));
    assert!(out.contains("rm -r '") && shared.exists(), "убирает человек: {out}");
}

#[test]
fn odd_answers_of_claude_and_bd_and_a_full_disk() {
    let s = Stand::new("odd");
    for name in ["looked", "null", "empty", "bare"] {
        s.file(name, "");
    }
    s.file("free", "1000");
    let out = s.run(&["run", "--group", "rel", "--detach"]);
    assert!(out.status.success(), "{}", text(&out));
    s.until(&["log"], "на диске свободно 0.0 ГБ, а для рабочей копии задачи нужно 5.0");
    s.file("forgetful", "");
    s.until(&["log"], "bd list вернул пусто");
    assert!(s.calls().is_empty(), "сессий не было: {:?}", s.calls());
    assert!(!text(&s.run(&["status"])).contains("очереди нет"), "пустой список — не конец работы");
    fs::remove_file(s.root.join("forgetful")).unwrap();
    fs::remove_file(s.root.join("free")).unwrap();
    s.until(&["status"], "очереди нет");
    assert_eq!(s.calls().len(), 2);
    let log = text(&s.run(&["log"]));
    assert_eq!(log.matches("список сессий недоступен").count(), 1, "{log}");
}

#[test]
fn a_flaky_check_is_listed_and_does_not_wake_the_session() {
    let s = Stand::new("flaky");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("looked", "");
    let check = "[ -e \"$STAND/seen\" ] && exit 0\ntouch \"$STAND/seen\"; echo FAIL cart; exit 1\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("shop-1: проверка нестабильна: упала и прошла на том же коде"), "{out}");
    assert!(out.contains("сделано: shop-1") && s.calls().len() == 1, "{out}");
    assert!(s.run(&["stop"]).status.success());
    let list = text(&s.run(&["flaky"]));
    assert!(list.contains("  shop-1\n    FAIL cart\n"), "{list}");
    let digest = || text(&s.run(&["digest", "--since", "00:00"]));
    let told = digest();
    assert!(told.contains("повторила упавшую проверку, и она прошла: FAIL cart"), "{told}");
    assert!(told.contains("завести задачу о проверке: bdvr flaky --task shop-1"), "{told}");
    let filed = text(&s.run(&["flaky", "--task", "shop-1"]));
    assert!(filed.contains("отложена в shop-9: Нестабильная проверка: FAIL cart"), "{filed}");
    assert!(!digest().contains("bdvr flaky --task"), "задача уже есть: {}", digest());
    assert_eq!(s.run(&["flaky", "--task", "shop-1"]).status.code(), Some(1));
    s.run(&["flaky", "--clear"]);
    assert_eq!(text(&s.run(&["flaky"])), "нестабильных проверок не было\n");
}

#[test]
fn a_task_over_the_token_limit_waits_for_a_person_and_the_limit_is_remembered() {
    let s = Stand::new("cap_tokens");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("пределы: задача $40 или 20 млн токенов на все её сессии"), "{dry}");
    // Поддельная сессия стоит чуть больше миллиона.
    let out = s.run(&["run", "--group", "rel", "--cap-tokens", "1"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    let said = "shop-1: потрачено 1,0 млн токенов, больше потолка";
    assert!(text(&out).contains(said), "{}", text(&out));
    assert!(s.run(&["retry", "1"]).status.success());
    let more = text(&s.run(&["resume"]));
    assert!(more.contains("сессия sshop-1 продолжена") && !more.contains("больше потолка"), "{more}");
}

#[test]
fn a_bug_session_is_told_to_reproduce_first_and_the_dry_run_names_its_limit() {
    let s = Stand::new("bug_rule");
    s.file("looked", "");
    let task = |kind| {
        format!(r#"[{{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"],"issue_type":"{kind}"}}]"#)
    };
    let dry = |args: &[&str]| text(&s.run(&[&["run", "--group", "rel", "--dry-run"], args].concat()));
    s.file("tasks.json", &task("bug"));
    let bug = dry(&[]);
    assert!(bug.contains("20 млн токенов на все её сессии (баг — 3 млн)"), "{bug}");
    assert!(bug.contains("one command that fails on exactly this bug") && bug.contains("`question`"), "{bug}");
    assert!(bug.contains("why the checks missed it"), "{bug}");
    assert!(dry(&["--prompt", "сделай {id}"]).contains("fails on exactly this bug"), "и чужой команде");
    assert!(dry(&["--cap-tokens", "1"]).contains("(баг — 1 млн)"), "меньший из двух");
    s.file("tasks.json", &task("task"));
    let other = dry(&[]);
    assert!(!other.contains("fails on exactly this bug"), "{other}");
}

#[test]
fn a_task_without_criteria_is_named_before_the_start_and_waits_for_a_person() {
    let s = Stand::new("no_criteria");
    let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"],"acceptance_criteria":"работает"}]"#;
    fs::write(s.root.join("tasks.json"), tasks).unwrap();
    let next = text(&s.run(&["next", "--group", "rel"]));
    let mark = "нет критериев приёмки";
    assert!(next.lines().any(|l| l.contains("shop-1") && l.ends_with(mark)), "{next}");
    assert_eq!(next.matches(mark).count(), 1, "{next}");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains(&format!("shop-1: {mark}")) && dry.contains("/bdvr-implement shop-2"), "{dry}");

    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "shop-2: сделана");
    assert!(!s.calls().iter().any(|c| c.iter().any(|a| a.contains("shop-1"))), "на неё ничего не потрачено");
    let log = text(&s.run(&["log"]));
    assert!(log.contains(&format!("{mark}: допишите их или верните как есть — bdvr retry shop-1")), "{log}");
    assert!(s.run(&["retry", "shop-1"]).status.success());
    assert_eq!(queue.wait().unwrap().code(), Some(0), "{}", text(&s.run(&["log"])));
}

#[test]
fn a_merged_task_is_reverted_after_the_queue_is_forgotten_and_waits_for_a_person() {
    let s = Stand::new("revert");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    let early = s.run(&["revert", "shop-1", "--base", "rel-integration"]);
    assert_eq!(early.status.code(), Some(1), "{}", text(&early));
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(0));
    assert!(s.run(&["stop"]).status.success());
    let nowhere = text(&s.run(&["revert", "shop-1"]));
    assert!(nowhere.contains("нет ветки develop"), "{nowhere}");

    let back = "вернуть: bdvr revert shop-1 --base rel-integration";
    let digest = || text(&s.run(&["digest", "--since", "00:00"]));
    let told = digest();
    assert_eq!(
        (told.matches("shop-1 «Схема» — влила в rel-integration").count(), told.matches(back).count()),
        (1, 1),
        "{told}"
    );
    let there = bare(&s, "server");
    s.file("project/.bdv/config.json", r#"{"git":{"push":"all"}}"#);
    let out = s.run(&["revert", "shop-1", "--base", "rel-integration"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(heads(&there), BTreeMap::new(), "названная ветка на сервер сама не уходит");
    let tip = s.git(&["rev-parse", "rel-integration"]).trim().to_owned();
    assert!(text(&out).contains(&format!("убрана из rel-integration коммитом {tip}")), "{}", text(&out));
    assert_eq!(s.git(&["log", "-1", "--format=%s", "rel-integration"]).trim(), "Revert shop-1: Схема");
    assert!(!s.git(&["ls-tree", "--name-only", "rel-integration"]).contains("shop-1.txt"));
    let told = digest();
    assert!(told.contains("shop-1 «Схема» — влила в rel-integration") && !told.contains(back), "{told}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    let label = written.find("label add shop-1 ready-for-human").expect("метка");
    assert!(label < written.find("reopen shop-1").expect("открыта"), "{written}");
    assert!(written.contains(&format!("коммитом {tip}")), "{written}");
    // Очередь сама её не возьмёт.
    fs::remove_file(s.root.join("calls")).unwrap();
    s.run(&["run", "--group", "rel"]);
    assert!(s.calls().is_empty());
}

#[test]
fn a_check_that_blinks_the_third_time_is_put_off_as_one_task() {
    let s = Stand::new("blinks");
    let task = |n: u32| format!(r#"{{"id":"shop-{n}","status":"open","title":"Схема","labels":["group:rel"]}}"#);
    s.file("tasks.json", &format!("[{}]", [1, 2, 3, 4].map(task).join(",")));
    s.file("looked", "");
    let check =
        "[ -e \"$STAND/seen-$BDV_TASK\" ] && exit 0\ntouch \"$STAND/seen-$BDV_TASK\"; echo FAIL cart_sum; exit 1\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert_eq!(out.matches("проверка нестабильна").count(), 4, "{out}");
    assert_eq!(out.matches("Отложена в shop-9: Нестабильная проверка: FAIL cart_sum").count(), 1, "{out}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("--title=Нестабильная проверка").count(), 1, "{written}");
    assert!(written.contains("defer shop-9"), "{written}");
}

#[test]
fn the_report_of_a_session_is_checked_and_starts_the_merge() {
    let s = Stand::new("report");
    let _stopped = Stopped(&s);
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("looked", "");
    s.file("wordless", "");
    fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
    s.file("project/.bdv/check", "true\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    // Команду зовёт сессия из рабочей копии задачи.
    let report = |json: &str| {
        s.file("report.json", json);
        let mut c = s.command(&["report", "shop-1"]);
        let copy = s.root.join("project/.claude/worktrees/shop-1");
        if copy.exists() {
            c.current_dir(copy);
        }
        c.stdin(fs::File::open(s.root.join("report.json")).unwrap()).output().unwrap()
    };
    let good = r#"{"status":"ready","why":["скидка в cart.rs"],"not_verified":[]}"#;
    let early = report(good);
    assert!(
        early.status.code() == Some(1) && text(&early).contains("no queue is working on shop-1"),
        "{}",
        text(&early)
    );

    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["log"], "сессия sshop-1 запущена");
    let bad = report(r#"{"status":"ready","changed":"скидка"}"#);
    assert_eq!(bad.status.code(), Some(1));
    assert!(text(&bad).contains("changed: expected a list of strings"), "{}", text(&bad));
    assert!(!text(&s.run(&["log", "shop-1"])).contains("Агент в конце: ## "));
    // Подделка пишет слова сессии временем на секунду вперёд, а отчёт старше последних слов не в счёт.
    thread::sleep(Duration::from_secs(1));
    let saved = report(good);
    assert_eq!(saved.status.code(), Some(0), "{}", text(&saved));
    s.file("agents.json", "[]");
    s.until(&["status"], "очереди нет");
    let log = text(&s.run(&["log", "shop-1"]));
    assert!(log.contains("влита в rel-integration"), "{log}");
    // Файлы, коммит и итог проверок дописала очередь: сессия их не присылала.
    assert!(log.contains("## Why\n- скидка в cart.rs\n\n## Commits\n- "), "{log}");
    assert!(log.contains(" shop-1\n\n## Files\n- shop-1.txt\n\n## Checks\n- проверка проекта: "), "{log}");
    // `resume --detach` оставляет процесс очереди: без остановки он живёт после теста.
    s.run(&["stop"]);
    let left = wait_stopped(&s);
    assert!(left.is_empty(), "очередь стенда осталась: {left:?}");
}

/// Очередь с сессией, которая не кончит никогда.
fn endless(name: &str, owner: u32) -> (Stand, Child) {
    let s = Stand::new(name);
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    let mut run = s.command(&["run", "--group", "rel"]);
    let run = run.env("STAND_OWNER", owner.to_string()).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["log"], "уже работает сессия sshop-1");
    (s, run)
}

/// Код выхода и слова очереди, которая должна закончиться сама.
fn ends(mut run: Child) -> (Option<i32>, String) {
    let since = Instant::now();
    while run.try_wait().unwrap().is_none() {
        if since.elapsed() > HANG {
            run.kill().unwrap();
        }
        thread::sleep(Duration::from_millis(100));
    }
    let out = run.wait_with_output().unwrap();
    (out.status.code(), text(&out))
}

#[test]
fn a_queue_ends_with_the_test_run_that_started_it() {
    let mut owner = Command::new("sleep").arg("600").spawn().unwrap();
    let (_s, run) = endless("orphan", owner.id());
    owner.kill().unwrap();
    owner.wait().unwrap();
    let (code, said) = ends(run);
    assert_eq!(code, Some(130), "{said}");
}

#[test]
fn a_queue_whose_project_was_removed_ends_and_says_why() {
    let (s, run) = endless("no_project", process::id());
    fs::rename(s.root.join("project"), s.root.join("moved")).unwrap();
    let (code, said) = ends(run);
    assert_eq!(code, Some(130), "{said}");
    assert!(said.contains("/no_project/project больше нет, очередь закончена"), "{said}");
}

#[test]
fn a_queue_nobody_reads_finishes_its_tasks() {
    let s = Stand::new("unread");
    let run = s.command(&["run", "--group", "rel"]).stdout(unread()).stderr(unread()).status().unwrap();
    assert_eq!(run.code(), Some(0));
    let log = s.command(&["log"]).stdout(unread()).output().unwrap();
    assert_eq!((log.status.code(), text(&log)), (Some(0), String::new()), "закрытый вывод — не сбой");
    assert!(text(&s.run(&["log"])).contains("shop-2: сделана за "));
}

/// Останавливает очередь стенда, даже если тест упал посреди: `resume --detach` иначе живёт дальше.
struct Stopped<'a>(&'a Stand);

impl Drop for Stopped<'_> {
    fn drop(&mut self) {
        self.0.run(&["stop"]);
        wait_stopped(self.0);
    }
}

/// Ждёт, пока не пропадут процессы стенда; отдаёт те, что остались.
fn wait_stopped(s: &Stand) -> Vec<String> {
    let since = Instant::now();
    loop {
        let left = stand_processes(s);
        if left.is_empty() || since.elapsed() > HANG {
            return left;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Процессы, чья командная строка называет папку стенда (`…/report/project …`).
fn stand_processes(s: &Stand) -> Vec<String> {
    let prefix = format!("{}/", s.root.display());
    let ps = Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap();
    text(&ps).lines().filter(|l| l.contains(&prefix)).map(str::to_owned).collect()
}

#[test]
fn resume_leads_the_queue_itself_when_the_running_one_was_just_ending() {
    let s = Stand::new("resume_late");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("asked", "");
    let mut first = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "какой цвет?");
    assert!(s.run(&["pause"]).status.success());
    first.wait().unwrap();
    // Очередь, которая прочла поручения в последний раз, но замок ещё держит.
    let project = s.root.join("project").canonicalize().unwrap();
    let lock = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap().lock().unwrap();
    // Замок уже у новой, а настройки она читает дольше обычного: пауза, которую просят в этот миг, — к ней.
    let slow =
        "#!/bin/sh\ncase \"$*\" in *symbolic-ref*) sleep 1;; esac\nPATH=${PATH#*:}; export PATH\nexec git \"$@\"\n";
    symlink(script("git", slow), s.root.join("bin/git")).unwrap();
    let late = s.command(&["resume"]).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["log"], "сессия sshop-1 запущена");
    thread::sleep(Duration::from_millis(500));
    drop(lock);
    s.until(&["pause"], "новых задач очередь не возьмёт");
    let (_, said) = ends(late);
    assert!(!said.contains("передано очереди"), "передавать было некому: {said}");
}

#[test]
fn a_question_calls_the_person_once_and_quiet_calls_nobody() {
    let one = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#;
    // Вопрос очередь ждёт, пока её не поставят на паузу.
    let until_asked = |s: &Stand, args: &[&str]| {
        let queue = s.command(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        s.until(&["status"], "какой цвет?");
        s.until(&["pause"], "новых задач очередь не возьмёт");
        text(&queue.wait_with_output().unwrap())
    };
    let s = Stand::new("calls");
    s.file("tasks.json", one);
    s.file("asked", "");
    // Команда уведомлений зависла: очередь ждёт её пять секунд и идёт дальше.
    s.file("stuck", "");
    let said = until_asked(&s, &["run", "--group", "rel"]);
    assert_eq!(said.matches("уведомление не показать").count(), 1, "{said}");
    fs::remove_file(s.root.join("stuck")).unwrap();
    until_asked(&s, &["resume"]);
    let called = fs::read_to_string(s.root.join("called")).unwrap();
    // Отдельной строкой — значит, отдельным аргументом, а не частью скрипта.
    let asked = called.lines().filter(|l| *l == "project, shop-1: спрашивает: какой цвет?").count();
    assert_eq!(asked, 1, "{called}");

    let s = Stand::new("calls_quiet");
    s.file("tasks.json", one);
    s.file("asked", "");
    until_asked(&s, &["run", "--group", "rel", "--quiet"]);
    until_asked(&s, &["resume"]);
    assert!(!s.root.join("called").exists());
}

#[test]
fn a_question_without_an_answer_is_given_back_to_its_agent() {
    let s = Stand::new("decides");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:medium"]}]"#,
    );
    s.file("asked", "");
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"answers":{"medium":"now"}}"#);
    let out = s.run(&["run", "--group", "rel"]);
    let (said, read) = (text(&out), |name| fs::read_to_string(s.root.join(name)).unwrap_or_default());
    assert!(out.status.success(), "{said}");
    assert!(said.contains("агент решает сам"), "{said}");
    let (calls, written) = (read("calls"), read("written"));
    assert_eq!(calls.matches("Nobody answered your question on the task `shop-1`: какой цвет?").count(), 1, "{calls}");
    assert_eq!(written.matches(" ANSWER: ").count(), 1, "{written}");
    assert!(written.contains("это пишет очередь. Агент, реши сам"), "{written}");
}

#[test]
fn the_persons_own_command_gets_the_call_and_its_output_is_shown_nowhere() {
    let one = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#;
    let ran = |name: &str, state: &str, command: &str, args: &[&str]| {
        let s = Stand::new(name);
        s.file("tasks.json", one);
        s.file("asked", r#"[{"text":"QUESTION: $(touch pwned); какой цвет?"}]"#);
        fs::create_dir_all(s.root.join("home/bin")).unwrap();
        std::os::unix::fs::symlink(script("tell", TELL), s.root.join("home/bin/tell")).unwrap();
        fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
        s.file("home/.config/bdvr/config.json", &format!(r#"{{"queue":{{"call_command":"{command}"}}}}"#));
        if !state.is_empty() {
            s.file(state, "");
        }
        let queue = s.command(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        s.until(&["status"], "какой цвет?");
        s.until(&["pause"], "новых задач очередь не возьмёт");
        let said = text(&queue.wait_with_output().unwrap());
        let shown = said.clone() + &text(&s.run(&["log"])) + &text(&s.run(&["status"]));
        assert!(!shown.contains("tok-3f9a"), "{shown}");
        (s, said)
    };
    let run = ["run", "--group", "rel"];
    let why = "project, shop-1: спрашивает: $(touch pwned); какой цвет?";

    let (s, said) = ran("tell", "", "~/bin/tell", &run);
    let told = fs::read_to_string(s.root.join("told")).unwrap();
    assert!(told.starts_with(&format!("2\nbdvr\n{why}\n")), "{told}");
    assert!(!s.root.join("project/pwned").exists() && !s.root.join("home/pwned").exists());
    assert!(!said.contains("уведомление не показать"), "{said}");

    let failing = [("tell_broken", "tell-fails", "~/bin/tell"), ("tell_mute", "tell-mute", "~/bin/tell")];
    for (name, state, command) in failing.into_iter().chain([("tell_gone", "", "~/bin/gone")]) {
        let (s, said) = ran(name, state, command, &run);
        assert_eq!(said.matches("уведомление не показать: queue.call_command").count(), 1, "{name}: {said}");
        let called = fs::read_to_string(s.root.join("called")).unwrap();
        assert!(called.contains(why), "{name}: {called}");
    }

    let (s, _) = ran("tell_quiet", "", "~/bin/tell", &["run", "--group", "rel", "--quiet"]);
    assert!(!s.root.join("told").exists() && !s.root.join("called").exists());
}

#[test]
fn while_the_window_tells_the_person_the_queue_does_not_repeat_it() {
    let s = Stand::new("tell_window");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("asked", r#"[{"text":"QUESTION: какой цвет?"}]"#);
    fs::create_dir_all(s.root.join("home/bin")).unwrap();
    std::os::unix::fs::symlink(script("tell", TELL), s.root.join("home/bin/tell")).unwrap();
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"queue":{"call_command":"~/bin/tell"}}"#);
    let window = bdvr::notify::take_over(&s.root.join("home")).unwrap();
    let queue = s.command(&["run", "--group", "rel"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    s.until(&["status"], "какой цвет?");
    s.until(&["pause"], "новых задач очередь не возьмёт");
    queue.wait_with_output().unwrap();
    drop(window);
    // Своя команда — другая дорога, часто на телефон: окно её не заменяет.
    let told = fs::read_to_string(s.root.join("told")).unwrap();
    assert!(told.contains("project, shop-1: спрашивает: какой цвет?"), "{told}");
    let called = fs::read_to_string(s.root.join("called")).unwrap_or_default();
    assert!(!called.contains("shop-1"), "{called}");
}

#[test]
fn files_named_in_the_task_come_with_the_first_message() {
    let s = Stand::new("attached");
    s.file("project/cart.rs", "fn cart() {}\n");
    let big = format!("{}fn total() {{\n    kumkvat();\n}}\n", "filler();\n".repeat(4000));
    s.file("project/big.rs", &big);
    s.git(&["add", "cart.rs", "big.rs"]);
    s.git(&["commit", "-qm", "код"]);
    s.file(
        "tasks.json",
        r###"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"],"parent":"shop-5","description":"## Where to look\n- `cart.rs`, `gone.rs`\n- `big.rs`: `total`"},
{"id":"shop-5","status":"open","title":"Витрина","issue_type":"epic","description":"цель: арбузы"}]"###,
    );
    s.file("looked", "");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("уйдёт описание задачи с комментариями и эпиком (") && !dry.contains("арбузы"), "{dry}");
    assert!(dry.contains("с первым сообщением уйдут файлы: cart.rs (0,0 КиБ)") && !dry.contains("fn cart"), "{dry}");
    assert!(dry.contains("уйдут куски файлов: big.rs, строки 4001-4003") && !dry.contains("kumkvat"), "{dry}");
    let checked = text(&s.run(&["check", "--group", "rel"]));
    assert!(checked.contains("файла из «Where to look» нет в проекте: shop-1: gone.rs"), "{checked}");
    let own = text(&s.run(&["run", "--group", "rel", "--dry-run", "--prompt", "сделай {id}"]));
    assert!(!own.contains("cart.rs") && !own.contains("описание задачи"), "чужая команда — без добавок: {own}");
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(0));
    // Файл — из рабочей копии задачи, хотя до запуска её ещё не было.
    let calls = s.calls().concat().join("\n");
    assert!(calls.contains("/.claude/worktrees/shop-1/cart.rs\""), "{calls}");
    // Куски — отдельным файлом вне рабочей копии; в сообщении их текста нет.
    let at = calls.split("@\"").find_map(|c| c.split_once("excerpts/shop-1.md\"")).map(|c| c.0).unwrap();
    assert!(!at.contains("worktrees/shop-1") && calls.contains(&format!("@\"{at}briefs/shop-1.md\"")), "{calls}");
    let handed = |name: &str| fs::read_to_string(s.root.join(name)).unwrap();
    let excerpts = handed("handed-excerpts-sshop-1");
    assert!(excerpts.contains("4002\t    kumkvat();") && !calls.contains("kumkvat"), "{excerpts}\n{calls}");
    // Справка — тоже, и о ветке в ней сказано по уже готовой копии.
    let brief = handed("handed-briefs-sshop-1");
    assert!(brief.contains("# Epic shop-5: Витрина") && brief.contains("цель: арбузы"), "{brief}");
    assert!(brief.contains("No commits of its own") && !calls.contains("арбузы"), "{brief}\n{calls}");
    for name in ["briefs", "excerpts"] {
        assert!(!Path::new(&format!("{at}{name}/shop-1.md")).exists(), "после задачи {name} не нужны");
    }
}

#[test]
fn tidy_makes_put_off_tasks_and_runs_after_a_spec_only_when_turned_on() {
    let s = Stand::new("tidy");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    let nothing = text(&s.run(&["tidy"]));
    assert!(nothing.contains("убирать нечего") && !s.root.join("tidied").exists(), "{nothing}");

    let body: String = (0..120).map(|i| format!("    step({i});\n")).collect();
    s.file("project/cart.rs", &format!("fn total() {{\n{body}}}\n"));
    s.git(&["add", "cart.rs"]);
    s.git(&["commit", "-qm", "код"]);
    let dry = text(&s.run(&["tidy", "--dry-run"]));
    assert!(dry.contains("cart.rs:1 — функция total на 122 строк") && !s.root.join("tidied").exists(), "{dry}");

    assert!(text(&s.run(&["tidy", "--every", "1"])).contains("после каждой влитой спецификации"));
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("заведена shop-9: Разделить total") && said.contains("bd undefer shop-9"), "{said}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    for line in ["Поведение прежнее", "tidy: function cart.rs total", "defer shop-9", "label add shop-9 group:tidy"]
    {
        assert!(written.contains(line), "нет {line}: {written}");
    }
    assert!(fs::read_to_string(s.root.join("tidy-prompt")).unwrap().contains("0. cart.rs:1"));
    assert!(text(&s.run(&["digest", "--since", "2026-01-01"])).contains("уборка: 1 тыс."));
}

#[test]
fn after_an_epic_only_the_chosen_kinds_of_junk_go() {
    let s = Stand::new("clean-after");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    let closed = ["shop-1", "shop-2", "shop-3", "shop-4"];
    let more: String =
        closed.iter().map(|id| format!(r#",{{"id":"{id}","status":"closed","title":"Было"}}"#)).collect();
    s.file("tasks.json", &EPIC.replace(']', &format!("{more}]")));
    // Всё игнорируемое: иначе копию удержало бы незакоммиченное, а не чужой файл.
    s.file("project/.git/info/exclude", ".claude/worktrees\n.env*\n");
    let copy = |id: &str| s.root.join("project/.claude/worktrees").join(id);
    for id in ["shop-1", "shop-2", "shop-3"] {
        s.git(&["worktree", "add", "-q", "-b", id, &format!(".claude/worktrees/{id}"), "develop"]);
    }
    s.file("project/.claude/worktrees/shop-2/.env.local", "KEY=1\n");
    s.git(&["-C", ".claude/worktrees/shop-3", "commit", "-q", "--allow-empty", "-m", "не влито"]);
    for branch in ["shop-4", "mine"] {
        s.git(&["branch", branch, "develop"]);
    }
    s.file("project/notes.csv", "1\n");
    assert!(s.run(&["config", "set", "clean.copies", "да"]).status.success());

    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("уборка после эпика. Убрано: 1"), "{said}");
    assert!(!copy("shop-1").exists() && copy("shop-2").join(".env.local").exists() && copy("shop-3").exists());
    let left = heads(&s.root.join("project"));
    assert!(!left.contains_key("shop-1"), "{left:?}");
    for branch in ["shop-2", "shop-3", "shop-4", "mine"] {
        assert!(left.contains_key(branch), "нет {branch}: {left:?}\n{said}");
    }
    assert!(s.root.join("project/notes.csv").exists());
}

/// Уборка идёт минутами, а ветки спецификации к этому времени уже нет.
#[test]
fn a_queue_killed_during_the_tidying_closes_the_spec_when_resumed() {
    let s = Stand::new("cut-tidy");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("tasks.json", EPIC);
    let body: String = (0..120).map(|i| format!("    step({i});\n")).collect();
    s.file("project/cart.rs", &format!("fn total() {{\n{body}}}\n"));
    s.git(&["add", "cart.rs"]);
    s.git(&["commit", "-qm", "код"]);
    s.run(&["tidy", "--every", "1"]);
    s.file("cut", "");
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert!(out.status.code().is_none() && !s.root.join("cut").exists(), "{}", text(&out));
    assert!(!heads(&s.root.join("project")).contains_key("shop-5-integration"));
    let landed = s.git(&["rev-parse", "develop"]);
    let sessions = s.calls().len();
    let out = s.run(&["resume"]);
    assert!(out.status.success() && text(&out).contains("shop-5: проверен целиком и закрыт"), "{}", text(&out));
    assert_eq!((s.git(&["rev-parse", "develop"]), s.calls().len()), (landed, sessions));
}

#[test]
fn a_merged_spec_only_reminds_about_the_architecture_check_when_turned_on() {
    let s = Stand::new("arch-due");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    assert!(text(&s.run(&["arch", "--every", "1"])).contains("после каждой влитой спецификации"));
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("пора проверить архитектуру: bdvr arch"), "{said}");
    assert!(!s.root.join("arched").exists(), "сама очередь проверку не запускает");
}

#[test]
fn bench_redoes_a_closed_task_in_copies_and_acceptance_decides() {
    let s = Stand::new("bench");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","description":"Положить shop-1.txt","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API"}]"#,
    );
    s.file("check.sh", "[ -s shop-1.txt ] || exit 1\n[ -z \"$BENCH_KEY\" ] || exit 1\n");
    let script = s.root.join("check.sh");
    let add =
        s.run(&["accept", "add", "shop-1", "--name", "file", "--what", "файл", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");

    let refused = s.run(&["bench", "small", "--add", "shop-2"]);
    assert!(!refused.status.success() && text(&refused).contains("ещё не сделана"), "{}", text(&refused));
    for _ in 0..2 {
        let added = text(&s.run(&["bench", "small", "--add", "shop-1"]));
        assert!(added.contains("shop-1: в наборе, проверок 1"), "{added}");
    }
    let state = |s: &Stand| (s.git(&["for-each-ref"]), s.git(&["status", "--porcelain"]), s.git(&["worktree", "list"]));
    let tasks = || fs::read_to_string(s.root.join("tasks.json")).unwrap();
    let (before, listed) = (state(&s), tasks());
    let written = || fs::read_to_string(s.root.join("written")).unwrap_or_default();
    let noted = written();

    // Хуки из настроек пробная сессия получает те же: иначе bench не сравнил бы, что даёт ключ.
    assert!(s.run(&["config", "set", "session.long_output", "10000"]).status.success());
    let base = ["bench", "small", "--model", "haiku", "--effort", "low"];
    let ask = s.run(&base);
    assert!(text(&ask).contains("сессий: 3") && text(&ask).contains("--agree 6"), "{}", text(&ask));
    let wrong = s.run(&[&base[..], &["--agree", "5"]].concat());
    assert_eq!((ask.status.code(), wrong.status.code()), (Some(3), Some(3)));
    assert!(!s.root.join("bench-args").exists(), "без согласия ничего не запущено");
    assert!(!s.run(&[&base[..], &["--runs", "2"]].concat()).status.success(), "меньше трёх раз нельзя");

    let agreed = [&base[..], &["--agree", "6"]].concat();
    // Имя, которое сессия дописала в .bdv/env, до проверок не доходит.
    let out = text(&s.command(&agreed).env("BENCH_KEY", "secret").output().unwrap());
    assert!(out.contains("принято 2 из 3, 6 тыс. токенов"), "{out}");
    let again = text(&s.run(&agreed));
    assert!(again.contains("было     2/3  2 тыс. (1 тыс.–3 тыс.)") && again.contains("токены — больше"), "{again}");
    let shown = text(&s.run(&["bench", "small"]));
    assert!(shown.contains("в наборе small задач: 1") && shown.contains("всего было"), "{shown}");

    assert_eq!((before, listed, noted), (state(&s), tasks(), written()), "ветки и beads не тронуты");
    let saw = fs::read_to_string(s.root.join("bench-saw")).unwrap();
    assert!(!saw.contains("shop-1"), "готового решения в копии нет: {saw}");
    assert!(fs::read_to_string(s.root.join("bench-told")).unwrap().contains("Положить shop-1.txt"));
    let args = fs::read_to_string(s.root.join("bench-args")).unwrap();
    for part in ["--max-budget-usd\n2\n", "--model\nhaiku\n", "--effort\nlow\n", "Bash(bd *)", "/bench/small/**)"] {
        assert!(args.contains(part), "нет {part}: {args}");
    }
    assert!(args.contains(" hook output 10000"), "{args}");
    // Хук `Stop` ставится только с папкой отметок: без него пробная сессия шла бы не так, как в очереди.
    assert!(args.contains(" hook stop "), "{args}");
    // Пробная сессия настоящую базу задач не видит.
    assert!(args.contains(r#""BEADS_DIR":""#), "{args}");
    let base = format!(r#""BEADS_DIR":"{}""#, s.root.join("project/.beads").display());
    assert!(!args.contains(&base), "{args}");
    let dirs = fs::read_to_string(s.root.join("bench-dirs")).unwrap();
    assert!(dirs.lines().count() == 6 && dirs.lines().all(|d| !Path::new(d).exists()), "{dirs}");
    assert!(dirs.lines().all(|d| !d.starts_with(s.root.to_str().unwrap())), "{dirs}");

    s.file("limit", "");
    let out = s.run(&agreed);
    assert!(!out.status.success() && text(&out).contains("weekly limit"), "{}", text(&out));
}

#[test]
fn a_small_work_is_reviewed_within_a_smaller_limit() {
    let s = Stand::new("tight");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("pricey", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    let limit = || {
        let args = fs::read_to_string(s.root.join("look-args")).unwrap();
        args.split("--max-budget-usd\n").nth(1).unwrap().lines().next().unwrap().to_owned()
    };
    let out = text(&s.run(&["run", "--epic", "shop-5"]));
    assert!(out.contains("истрачен предел $2 для работы такого размера, у следующего будет $10"), "{out}");
    assert_eq!(limit(), "2");
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("влито в develop"), "{out}");
    assert_eq!(limit(), "10", "вернув очередь, человек согласился на полный предел");
}

#[test]
fn review_settings_reach_the_reviewer_and_a_project_cannot_turn_it_off() {
    let s = Stand::new("review-set");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
    s.file("project/.bdv/config.json", r#"{"review":{"enabled":false}}"#);
    let dry = |extra: &[&str]| text(&s.run(&[&["run", "--epic", "shop-5", "--dry-run"][..], extra].concat()));
    let plan = dry(&[]);
    assert!(plan.contains("ревью: модель opus, усилие high, исправлений — medium, кругов не больше 3, предел $10 (до 100 строк — $2, до 500 — $5)\n"), "{plan}");
    assert!(dry(&["--no-review"]).contains("ревью: выключено флагом --no-review\n"));
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"review":{"enabled":false}}"#);
    assert!(dry(&[]).contains("ревью: выключено настройкой\n"));
    let person = r#"{"review":{"model":"sonnet","effort":"low","budget":1,"small_budget":3,"fixes_effort":"low"}}"#;
    s.file("home/.config/bdvr/config.json", person);
    s.file("project/.bdv/config.json", "{}");
    let plan = dry(&[]);
    assert!(
        plan.contains(
            "усилие low, исправлений — low, кругов не больше 3, предел $1 (до 100 строк — $1, до 500 — $1)\n"
        ),
        "{plan}"
    );
    let out = text(&s.run(&["run", "--epic", "shop-5"]));
    assert!(out.contains("влито в develop"), "{out}");
    let args = fs::read_to_string(s.root.join("look-args")).unwrap();
    for flags in ["--model\nsonnet\n", "--effort\nlow\n", "--max-budget-usd\n1\n"] {
        assert!(args.contains(flags), "нет {flags}: {args}");
    }
}

#[test]
fn a_wrong_review_model_calls_the_human_and_resume_takes_the_fixed_one() {
    let s = Stand::new("review_model");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"review":{"model":"claude-opus-5-55"}}"#);
    // Повторять такое очередь стала бы без конца: ждём с пределом.
    let said = s.root.join("said");
    let mut run = s.command(&["run", "--epic", "shop-5"]).stdout(fs::File::create(&said).unwrap()).spawn().unwrap();
    let since = Instant::now();
    while run.try_wait().unwrap().is_none() {
        if since.elapsed() > HANG {
            run.kill().unwrap();
            panic!("очередь не остановилась: {}", fs::read_to_string(&said).unwrap());
        }
        thread::sleep(Duration::from_millis(200));
    }
    let out = fs::read_to_string(&said).unwrap();
    assert!(out.contains("ревью не ответило") && out.contains("claude-opus-5-55"), "{out}");
    s.file("home/.config/bdvr/config.json", r#"{"review":{"model":"sonnet"}}"#);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("review.model: \"claude-opus-5-55\" → \"sonnet\""), "{out}");
    assert!(!out.contains("влито в develop"), "{out}");
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("влито в develop"), "{out}");
}

#[test]
fn config_of_the_project_wins_and_a_bdv_file_is_imported_once() {
    use std::os::unix::fs::symlink;
    let s = Stand::new("config-project");
    let ok = |args: &[&str]| {
        let out = s.run(args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        String::from_utf8(out.stdout).unwrap()
    };
    let line = |key: &str| ok(&["config", key]).split_whitespace().collect::<Vec<_>>().join(" ");
    let file = s.root.join("project/.bdv/config.json");

    ok(&["config", "unset", "queue.cap", "--project"]);
    assert!(!file.exists(), "убирать было нечего");
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"queue":{"cap":15}}"#);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, r#"{"mine":{"a":1}}"#).unwrap();
    ok(&["config", "set", "queue.cap", "25", "--project"]);
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(json, serde_json::json!({"mine":{"a":1},"queue":{"cap":25}}));
    assert!(line("queue.cap").starts_with("queue.cap 25 этот проект "), "{}", line("queue.cap"));
    // Рабочая копия задачи свой файл не подсовывает: читается папка проекта.
    s.git(&["worktree", "add", "-q", "../copy"]);
    fs::create_dir_all(s.root.join("copy/.bdv")).unwrap();
    s.file("copy/.bdv/config.json", r#"{"queue":{"cap":99}}"#);
    let inner = text(&s.command(&["config", "queue.cap"]).current_dir(s.root.join("copy")).output().unwrap());
    assert!(inner.contains("этот проект") && inner.contains("25"), "{inner}");
    let dry = ok(&["run", "--all", "--no-branch", "--dry-run"]);
    assert!(dry.lines().any(|l| l.starts_with("queue.cap") && l.contains("25") && l.contains("этот проект")), "{dry}");
    ok(&["config", "unset", "queue.cap", "--project"]);
    assert!(line("queue.cap").starts_with("queue.cap 15 все проекты "));
    assert!(fs::read_to_string(&file).unwrap().contains("mine"));

    // Ссылку сторож слияния не видит: правка её цели прошла бы мимо него.
    fs::remove_file(&file).unwrap();
    fs::write(s.root.join("project/elsewhere.json"), r#"{"queue":{"cap":99}}"#).unwrap();
    symlink("../elsewhere.json", &file).unwrap();
    assert!(line("queue.cap").starts_with("queue.cap 15 все проекты "));
    assert!(!s.run(&["config", "set", "queue.cap", "3", "--project"]).status.success());
    assert!(fs::read_to_string(s.root.join("project/elsewhere.json")).unwrap().contains("99"));
    fs::remove_file(&file).unwrap();

    // bdv: взятое записано в файл человека, заданное раньше не затирается.
    let old = r#"{"ui":{"parallel":"3","tests":"later"},"agent":{"task_budget_usd":7}}"#;
    fs::create_dir_all(s.root.join("home/.config/bdv")).unwrap();
    s.file("home/.config/bdv/config.json", old);
    let said = ok(&["config", "import"]);
    for word in ["queue.parallel = 3", "ui.tests", "agent.task_budget_usd", "queue.cap"] {
        assert!(said.contains(word), "{word}: {said}");
    }
    assert!(line("queue.parallel").starts_with("queue.parallel 3 все проекты "));
    assert!(line("queue.cap").starts_with("queue.cap 15 все проекты "));
    assert_eq!(fs::read_to_string(s.root.join("home/.config/bdv/config.json")).unwrap(), old);
    let bdvr = s.root.join("home/.config/bdvr/config.json");
    let was = fs::read_to_string(&bdvr).unwrap();
    assert!(!ok(&["config", "import"]).contains("queue.parallel = 3"));
    assert_eq!(fs::read_to_string(&bdvr).unwrap(), was);
}

#[test]
fn the_week_limit_is_told_by_status_and_lifted_by_resume() {
    let s = Stand::new("week");
    s.file("looked", ""); // ревью дефектов не найдёт
    s.run(&["config"]); // показание прежнего запуска: без него первую задачу начинают, не дожидаясь `/usage`
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run", "--week-limit", "10"]));
    let line = dry.lines().find(|l| l.starts_with("queue.week_limit")).unwrap_or_else(|| panic!("{dry}"));
    assert!(line.contains("10    флаг запуска"), "{line}");
    // Поддельный claude говорит: неделя потрачена на 20%.
    let held = s.run(&["run", "--group", "rel", "--week-limit", "10", "--detach"]);
    assert_eq!(held.status.code(), Some(0), "{}", text(&held));
    s.until(&["status"], "ждёт shop-1: лимит «неделя»: потрачено 20%, предел 10%, сброс ");
    let status = text(&s.run(&["status"]));
    assert!(status.contains("bdvr config set queue.week_limit <N>, затем bdvr resume"), "{status}");
    assert!(status.contains("лимит «неделя»: 20% потрачено, предел 10%, "), "{status}");
    let json = text(&s.run(&["status", "--json"]));
    assert!(json.contains("\"kind\": \"week_limit\"") && json.contains("\"limit\": 10"), "{json}");
    assert!(s.calls().is_empty(), "{:?}", s.calls());
    assert!(s.run(&["config", "set", "queue.week_limit", "30"]).status.success());
    let more = text(&s.run(&["resume"]));
    assert!(more.contains("настройка queue.week_limit: было 10, стало 30"), "{more}");
    s.until(&["status"], "очереди нет");
}

/// bdvr-4kp.1: `/usage` отвечает минутами, а очередь вливает, начинает следующую и выходит, не
/// оставляя за собой `claude`.
#[test]
fn an_unanswered_usage_neither_holds_the_queue_nor_outlives_it() {
    let s = Stand::new("usage-hangs");
    s.file("looked", "");
    s.file("usage-hangs", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("shop-2"), "{log}");
    // Очередь кончилась раньше, чем запрос ответил или вышел его срок: о лимитах в ленте ни слова.
    assert!(!log.contains("не ответила") && !log.contains("/usage"), "{log}");
    let asked = fs::read_to_string(s.root.join("usage-pid")).unwrap();
    assert_eq!(asked.lines().count(), 1, "одновременно один запрос: {asked}");
    let alive = Command::new("kill").args(["-0", asked.trim()]).output().unwrap().status.success();
    assert!(!alive, "claude пережил очередь");

    let s = Stand::new("usage-stopped");
    s.file("usage-hangs", "");
    assert!(s.run(&["run", "--group", "rel", "--ask", "--detach"]).status.success());
    s.until(&["status"], "следующая — shop-2");
    let asked = fs::read_to_string(s.root.join("usage-pid")).unwrap();
    let alive = || Command::new("kill").args(["-0", asked.trim()]).output().unwrap().status.success();
    assert!(alive(), "запрос ещё идёт");
    assert!(s.run(&["stop"]).status.success());
    let since = std::time::Instant::now();
    while alive() && since.elapsed() < HANG {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(!alive(), "claude пережил остановленную очередь");
}

#[test]
fn delays_are_told_on_pause_and_only_while_the_queue_is_led() {
    let s = Stand::new("delays");
    s.run(&["config"]); // показание прежнего запуска: без него первую задачу начинают, не дожидаясь `/usage`
    let mut queue = s.command(&["run", "--group", "rel", "--week-limit", "10"]).spawn().unwrap();
    s.until(&["status"], "ждёт shop-1: лимит «неделя»");
    queue.kill().unwrap(); // kill -9: запись о задержке остаётся на доске
    queue.wait().unwrap();
    let status = text(&s.run(&["status"]));
    assert!(status.contains("никто не ведёт") && !status.contains("ждёт shop"), "{status}");
    assert!(status.contains("20% потрачено, предел 10%, "), "{status}");
    let json = text(&s.run(&["status", "--json"]));
    assert!(json.contains("\"delayed\": []"), "{json}");

    assert!(s.run(&["resume", "--detach"]).status.success());
    s.until(&["status"], "ждёт shop-1: лимит «неделя»");
    s.run(&["pause"]);
    s.until(&["status"], "вы поставили её на паузу");
    let status = text(&s.run(&["status"]));
    assert!(status.contains("ждёт shop-1: лимит «неделя»"), "{status}");
    assert!(s.run(&["stop"]).status.success());
}

const FABLE_SPENT: &str = r#"{"result":"Current week (all models): 40% used · resets 11am (Asia/Tashkent)\nCurrent week (Fable): 90% used · resets 11am (Asia/Tashkent)"}"#;

#[test]
fn a_week_window_of_an_unused_model_is_not_told_by_status() {
    let s = Stand::new("week-unused");
    s.file("usage", FABLE_SPENT);
    // Очередь стоит на вопросе «начинать ли», прочитав лимиты: пока она есть, status их печатает.
    assert!(s.run(&["run", "--group", "rel", "--ask", "--detach"]).status.success());
    s.until(&["status"], "лимит «неделя, Fable»: 90% потрачено");
    let status = text(&s.run(&["status"]));
    assert!(!status.contains("ждёт shop") && !status.contains("ждут shop"), "{status}");
    let json = text(&s.run(&["status", "--json"]));
    assert!(json.contains("\"delayed\": []"), "{json}");
    assert!(s.run(&["stop"]).status.success());
}

/// Сложность задачи без метки оценщик называет раньше, чем сверяется предел её модели.
#[test]
fn a_week_window_of_a_model_holds_the_task_the_rater_gives_it() {
    let s = Stand::new("week-rated");
    s.file("looked", "");
    s.file("usage", FABLE_SPENT);
    assert!(s.run(&["config", "set", "models.hard", "fable"]).status.success());
    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["status"], ": лимит «неделя, Fable»: потрачено 90%, предел 85%");
    s.until(&["status"], "сделано: shop-1");
    std::thread::sleep(std::time::Duration::from_secs(2));
    let started = s.calls().iter().map(|c| c.join(" ")).collect::<Vec<_>>();
    assert!(!started.iter().any(|c| c.contains("fable")), "{started:?}");
    assert!(s.run(&["stop"]).status.success());
}

#[test]
fn run_takes_defaults_from_the_settings_and_resume_applies_the_new_ones() {
    let s = Stand::new("defaults");
    s.file("looked", ""); // ревью дефектов не найдёт
    let set = |key: &str, value: &str| assert!(s.run(&["config", "set", key, value]).status.success(), "{key}");
    set("queue.ask", "да");
    set("queue.cap", "12");
    set("queue.effort", "model");
    set("queue.budget", "90");
    set("queue.prompt", "/bdvr-implement {id}");
    let dry = |extra: &[&str]| text(&s.run(&[&["run", "--group", "rel", "--dry-run"][..], extra].concat()));
    let line = |all: &str, key: &str| {
        let found = all.lines().find(|l| l.split_whitespace().next() == Some(key));
        found.unwrap_or_else(|| panic!("{key}: {all}")).split_whitespace().take(5).collect::<Vec<_>>().join(" ")
    };
    let out = dry(&[]);
    assert!(line(&out, "queue.ask").starts_with("queue.ask да все проекты"), "{out}");
    assert!(line(&out, "queue.pace").starts_with("queue.pace нет умолчание"), "{out}");
    assert!(
        out.contains("пределы: задача $12 или 20 млн токенов на все её сессии (баг — 3 млн), запуск $90, сутки нет"),
        "{out}"
    );
    assert!(!out.contains("--effort"), "model — без флага усилия: {out}");
    let out = dry(&["--ask=false", "--cap", "5", "--effort", "high", "--budget", "3"]);
    assert!(line(&out, "queue.ask").starts_with("queue.ask нет флаг запуска"), "{out}");
    assert!(line(&out, "queue.cap").starts_with("queue.cap 5 флаг запуска"), "{out}");
    assert!(out.contains("  --effort\n  high\n") && out.contains("запуск $3,"), "{out}");

    let asked = s.run(&["run", "--group", "rel"]);
    assert_eq!(asked.status.code(), Some(3), "{}", text(&asked));
    set("queue.ask", "нет");
    set("queue.cap", "1");
    let more = s.run(&["resume"]);
    assert!(text(&more).contains("настройка queue.ask: было да, стало нет"), "{}", text(&more));
    // Правка настроек во время очереди — ещё и согласие на новый файл.
    s.run(&["retry", "shop-2"]);
    let more = s.run(&["resume"]);
    assert_eq!(more.status.code(), Some(0), "{}", text(&more));
    assert!(text(&s.run(&["log"])).contains("настройка queue.ask: было да, стало нет"));
}

/// Идущая очередь читает bd и между шагами: главная ей не видна, пока не получит чужих блокеров,
/// а повтор после сбоя доделывает начатое.
#[test]
fn a_broken_merge_keeps_the_main_task_from_the_queue_until_the_repeat() {
    for (name, refuse) in [("text", "update shop-1 --description"), ("blocker", "dep add shop-1 shop-3")] {
        let s = Stand::new(&format!("merge_broken_{name}"));
        s.file(
            "tasks.json",
            r#"[{"id":"shop-1","status":"open","title":"Схема","description":"Первое","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","description":"Второе","labels":["group:rel"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-3","type":"blocks"}]},
{"id":"shop-3","status":"open","title":"Права","labels":["group:rel"]}]"#,
        );
        s.file("refuse", refuse);
        let failed = s.run(&["merge", "1", "2"]);
        assert!(!failed.status.success() && text(&failed).contains("повторите команду"), "{}", text(&failed));
        let tasks = || fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks().contains(r#""id":"shop-1","status":"deferred""#), "{name}: {}", tasks());
        let group = text(&s.run(&["group"]));
        assert!(group.contains("следующая shop-3"), "{name}: {group}");
        let alone = s.run(&["run", "--epic", "shop-1", "--dry-run"]);
        assert!(!alone.status.success() && text(&alone).contains("bdvr merge shop-1 shop-2"), "{}", text(&alone));

        let done = s.run(&["merge", "1", "2"]);
        assert!(done.status.success(), "{name}: {}", text(&done));
        let written = fs::read_to_string(s.root.join("written")).unwrap();
        let hidden = "defer shop-2\nupdate shop-1 --status deferred --add-label merging:shop-2\n";
        assert!(written.starts_with(hidden), "{written}");
        assert!(written.ends_with("update shop-1 --status open --remove-label merging:shop-2\n"), "{written}");
        assert!(written.contains("dep add shop-1 shop-3\n") && written.contains("Второе"), "{written}");
        assert!(tasks().contains(r#""id":"shop-1","status":"open""#) && !tasks().contains("merging:"), "{}", tasks());
    }
}

/// Доска с очередью — у основной папки: из рабочей копии взятые очередью задачи те же.
#[test]
fn merge_from_a_worktree_keeps_the_tasks_of_the_queue() {
    let s = Stand::new("merge_worktree");
    s.file("broken", "");
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(3));
    s.git(&["worktree", "add", "-q", "../copy"]);
    let out = s.command(&["merge", "shop-2", "shop-1"]).current_dir(s.root.join("copy")).output().unwrap();
    assert!(!out.status.success() && text(&out).contains("shop-1: уже в работе"), "{}", text(&out));
}

#[test]
fn wait_is_silent_until_the_queue_ends_and_tells_the_time_it_ran_out() {
    let s = Stand::new("wait_done");
    let none = s.run(&["wait"]);
    assert_eq!((none.status.code(), text(&none).contains("очереди нет")), (Some(1), true), "{}", text(&none));
    s.file("looked", "");
    held_check(&s);
    let mut queue = s.command(&["run", "--group", "rel"]).stdout(Stdio::null()).spawn().unwrap();
    s.until(&["log"], "проверяю и вливаю");
    let late = s.run(&["wait", "--timeout", "0"]);
    assert_eq!(late.status.code(), Some(4), "{}", text(&late));
    assert_eq!(text(&late), "срок вышел, очередь идёт: в работе shop-1; сделано задач: 0\n");
    s.file("go", "");
    let done = s.run(&["wait"]);
    assert_eq!((done.status.code(), text(&done).as_str()), (Some(0), "всё сделано\n"));
    assert!(queue.wait().unwrap().success());
    // Доска очередь забыла, а итог для экрана остался.
    let project = s.root.join("project").canonicalize().unwrap();
    let past = digest::past(&Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap()).unwrap();
    assert_eq!((past.name.as_str(), past.tasks, past.first_try), ("rel", 2, 2), "{past:?}");
    assert!(past.into.as_deref() == Some("rel-integration") && past.tokens > 0, "{past:?}");
    // Этапы всей группы остались на доске: по ним снимок окна покажет её путь.
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let stages: Vec<(Timestamp, Option<Stage>)> = board.note(&spans::stages("rel")).unwrap().unwrap_or_default();
    assert!(
        stages.iter().any(|m| m.1 == Some(Stage::Merge)) && stages.last().is_some_and(|m| m.1.is_none()),
        "{stages:?}"
    );
}

#[test]
fn wait_names_why_the_queue_needs_a_person_and_the_way_on() {
    let s = Stand::new("wait_asked");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("asked", "");
    let queue = s.command(&["run", "--group", "rel", "--quiet"]).stdout(Stdio::null()).spawn().unwrap();
    s.until(&["status"], "какой цвет?");
    // Вопрос задан раньше, чем начали ждать: команда выходит сразу, хотя очередь ещё идёт.
    let asked = s.run(&["wait", "--timeout", "2"]);
    assert_eq!(asked.status.code(), Some(3), "{}", text(&asked));
    assert!(text(&asked).contains("shop-1: спрашивает: какой цвет?"), "{}", text(&asked));
    assert!(text(&asked).contains("дальше: bdvr answer shop-1"), "{}", text(&asked));
    assert!(text(&asked).lines().count() <= 20);
    s.until(&["pause"], "новых задач очередь не возьмёт");
    queue.wait_with_output().unwrap();
    // Никто не ведёт: и об этом, и команда.
    let stands = s.run(&["wait", "--timeout", "2"]);
    assert_eq!(stands.status.code(), Some(3), "{}", text(&stands));
    assert!(
        text(&stands).contains("очередь стоит: вы поставили её на паузу\n  дальше: bdvr resume"),
        "{}",
        text(&stands)
    );
}

/// Три задачи без группы (метка «x» есть, чтобы поддельному bd было куда дописать свою): shop-2 ждёт shop-1, эпик shop-5 и закрытая shop-4 — для отказов.
const LOOSE: &str = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["x"]},
{"id":"shop-2","status":"open","title":"API","labels":["x"],"dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]},
{"id":"shop-3","status":"open","title":"Экран","labels":["group:run-shop-9"]},
{"id":"shop-4","status":"closed","title":"Старое","labels":["x"]},
{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"}]"#;

#[test]
fn named_tasks_run_as_their_own_group() {
    let s = Stand::new("named_tasks");
    s.file("tasks.json", LOOSE);
    let out = s.run(&["run", "2", "shop-1"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    // Порядок по связям, а не по тому, как названы; имя группы — по первой названной.
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    assert!(written(&s).contains("label add shop-2 group:run-shop-2"), "{}", written(&s));
    assert!(written(&s).contains("label add shop-1 group:run-shop-2"), "{}", written(&s));
    assert!(s.git(&["ls-tree", "--name-only", "run-shop-2-integration"]).contains("shop-2.txt"));
}

#[test]
fn a_named_task_waiting_for_an_unnamed_one_is_said_and_the_rest_go() {
    let s = Stand::new("named_waits");
    s.file("tasks.json", LOOSE);
    let out = s.run(&["run", "2", "3"]);
    let said = text(&out);
    assert!(
        said.contains("shop-1 застряла: не входит в запуск; ждут: shop-2. Двинуть: bdvr group add run-shop-2 shop-1"),
        "{said}"
    );
    assert!(!said.contains("shop-2 не начнётся"), "{said}");
    assert!(said.contains("сделано: shop-3"), "{said}");
    assert_eq!(out.status.code(), Some(3), "{said}");
}

#[test]
fn a_named_task_left_in_progress_is_said() {
    let s = Stand::new("named_in_progress");
    s.file(
        "tasks.json",
        &LOOSE.replacen(r#""id":"shop-1","status":"open""#, r#""id":"shop-1","status":"in_progress""#, 1),
    );
    let said = text(&s.run(&["run", "1", "3"]));
    assert!(said.contains("shop-1 не начнётся: в работе"), "{said}");
    assert!(said.contains("сделано: shop-3"), "{said}");
}

#[test]
fn named_tasks_are_refused_before_bd_is_written() {
    let s = Stand::new("named_refused");
    s.file("tasks.json", LOOSE);
    for (args, why) in [
        (&["run", "1", "4"][..], "shop-4 закрыта"),
        (&["run", "1", "77"][..], "нет задачи 77"),
        (&["run", "1", "5"][..], "shop-5 — эпик"),
        (&["run", "1", "shop-1"][..], "shop-1 названа дважды"),
        (&["run", "1", "--epic", "shop-5"][..], "cannot be used with"),
        (&["run", "1", "--group", "rel"][..], "cannot be used with"),
        (&["run", "1", "--all"][..], "cannot be used with"),
        (&["run"][..], "required"),
    ] {
        let out = s.run(args);
        assert!(!out.status.success() && text(&out).contains(why), "{args:?}: {}", text(&out));
        assert_eq!(written(&s), "", "{args:?}");
    }
    // Чужая открытая задача в группе с тем же именем пошла бы вместе с названными.
    s.file("tasks.json", &LOOSE.replace("group:run-shop-9", "group:run-shop-1"));
    let out = s.run(&["run", "1"]);
    assert!(text(&out).contains("в группе run-shop-1 уже есть другие задачи: shop-3"), "{}", text(&out));
    assert_eq!(written(&s), "");
}

#[test]
fn dry_run_of_named_tasks_writes_nothing() {
    let s = Stand::new("named_dry");
    s.file("tasks.json", LOOSE);
    let out = s.run(&["run", "2", "1", "--dry-run"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("группа run-shop-2: shop-1, shop-2"), "{said}");
    assert!(said.contains("/bdvr-implement shop-1"), "{said}");
    assert_eq!(written(&s), "", "{said}");
    assert!(s.calls().is_empty(), "{said}");
}

/// Аккаунт `work` в файле человека; отдаёт его папку.
fn with_account(s: &Stand) -> String {
    let work = s.root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let file = s.root.join("home/.config/bdvr/config.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let work = work.display().to_string();
    std::fs::write(file, format!(r#"{{"accounts":[{{"name":"work","dir":"{work}"}}]}}"#)).unwrap();
    work
}

/// По строке на запуск поддельного claude: имя папки аккаунта из `CLAUDE_CONFIG_DIR`, без неё — `main`.
fn seen(s: &Stand, file: &str) -> Vec<String> {
    let all = std::fs::read_to_string(s.root.join(file)).unwrap_or_default();
    all.lines().map(str::to_owned).collect()
}

#[test]
fn the_chosen_account_runs_the_queue_whatever_the_variable_says_later() {
    let s = Stand::new("account-named");
    s.file("looked", "");
    with_account(&s);
    s.file("usage-main", r#"{"result":"Current week (all models): 5% used · resets 11am (Asia/Tashkent)"}"#);
    let unknown = s.run(&["run", "--group", "rel", "--account", "nope"]);
    assert!(text(&unknown).contains("нет аккаунта «nope». Есть: main, work"), "{}", text(&unknown));
    s.run(&["config"]); // показания прежних запусков: без них первую задачу начинают, не дожидаясь `/usage`

    let mut queue = s.command(&["run", "--group", "rel", "--account", "work", "--week-limit", "10"]).spawn().unwrap();
    s.until(&["log"], "запас есть на аккаунте: main. Сама очередь не переключается");
    queue.kill().unwrap(); // kill -9: очередь остаётся на доске, поднимет её resume
    queue.wait().unwrap();
    assert!(seen(&s, "accounts").is_empty(), "{:?}", seen(&s, "accounts"));
    assert!(s.run(&["status", "--sessions"]).status.success());
    assert_eq!(seen(&s, "listed").last().map(String::as_str), Some("work"), "сессии очереди видны на её аккаунте");

    assert!(s.run(&["config", "set", "queue.week_limit", "30"]).status.success());
    let resumed = s.command(&["resume"]).env("CLAUDE_CONFIG_DIR", s.root.join("other")).output().unwrap();
    assert!(resumed.status.success(), "{}", text(&resumed));
    let launched = seen(&s, "accounts");
    assert!(!launched.is_empty() && launched.iter().all(|a| a == "work"), "{launched:?}");
}

#[test]
fn main_account_named_aloud_drops_the_variable_and_the_setting_is_the_default() {
    for (account, flag, want) in [("main", true, "main"), ("work", false, "work")] {
        let s = Stand::new(&format!("account-{account}"));
        s.file("looked", "");
        let work = with_account(&s);
        let mut args = vec!["run", "--group", "rel"];
        if flag {
            args.extend(["--account", account]);
        } else {
            assert!(s.run(&["config", "set", "queue.account", account]).status.success());
        }
        let other = if flag { work } else { s.root.join("other").display().to_string() };
        let ran = s.command(&args).env("CLAUDE_CONFIG_DIR", other).output().unwrap();
        assert!(ran.status.success(), "{}", text(&ran));
        let launched = seen(&s, "accounts");
        assert!(!launched.is_empty() && launched.iter().all(|a| a == want), "{launched:?}");
    }
}

/// Очередь остановили посреди работы сессии и начали на другом аккаунте, как сама она и советует.
#[test]
fn a_queue_on_another_account_waits_for_the_session_of_the_former_one() {
    let s = Stand::new("account-former");
    let _stopped = Stopped(&s);
    with_account(&s);
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    for (file, text) in [("looked", ""), ("wordless", ""), ("apart", "main")] {
        s.file(file, text);
    }
    assert!(s.run(&["run", "--group", "rel", "--account", "main", "--detach"]).status.success());
    s.until(&["log"], "сессия sshop-1 запущена");
    let copy = s.root.join("project/.claude/worktrees/shop-1");
    let agent = r#"{"id":"sshop-1","kind":"background","name":"shop-1 x","state":"working","cwd":"#;
    s.file("agents.json", &format!("[{agent}{copy:?}}}]"));
    assert!(s.run(&["stop"]).status.success());
    s.until(&["status"], "очереди нет");

    assert!(s.run(&["run", "--group", "rel", "--account", "work", "--detach"]).status.success());
    // Второй опрос сессий — уже после решения, начинать ли задачу.
    let polled = || seen(&s, "listed").iter().filter(|a| *a == "work").count() >= 3;
    for _ in 0..200 {
        if polled() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(polled(), "{}", text(&s.run(&["log"])));
    assert_eq!(seen(&s, "accounts"), ["main"], "вторая сессия в той же копии: {}", text(&s.run(&["log"])));
    let sessions = text(&s.run(&["status", "--sessions"]));
    assert!(sessions.contains("sshop-1"), "{sessions}");

    // Слово READY сессия пишет в журнал своего, прежнего аккаунта.
    let journal = s.root.join("home/.claude/projects/p/sshop-1-full.jsonl");
    let mut said = fs::read_to_string(&journal).unwrap();
    let last = said.lines().last().unwrap().replace(" без слова", "\\nREADY").replace(r#""id":"m""#, r#""id":"n""#);
    said.push_str(&last);
    said.push('\n');
    fs::write(&journal, said).unwrap();
    s.file("agents.json", "[]");
    s.until(&["status"], "очереди нет");
    let log = text(&s.run(&["log", "shop-1"]));
    assert!(log.contains("влита в rel-integration"), "{log}");
    assert_eq!(seen(&s, "accounts"), ["main"], "{log}");
}

/// `session.*` поменяли у идущей очереди: `resume` доносит их до следующих сессий без её перезапуска.
#[test]
fn a_running_queue_starts_the_next_sessions_with_the_settings_of_resume() {
    let s = Stand::new("session-live");
    let _stopped = Stopped(&s);
    fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
    fs::write(s.root.join("project/.mcp.json"), "{}").unwrap();
    fs::write(s.root.join("project/.bdv/config.json"), r#"{"session":{"tests":"later"}}"#).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "настройки"]);
    s.file("looked", "");
    s.file("wordless", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","parent":"shop-5"},
{"id":"shop-7","status":"open","title":"API","parent":"shop-5","dependencies":[{"issue_id":"shop-7","depends_on_id":"shop-6","type":"blocks"}]}]"#,
    );
    assert!(s.run(&["run", "--epic", "shop-5", "--detach"]).status.success());
    s.until(&["log"], "сессия sshop-6 запущена");
    assert!(s.run(&["config", "set", "session.tests", "part", "--project"]).status.success());
    assert!(s.run(&["config", "set", "session.mcp", "true", "--project"]).status.success());
    let resumed = text(&s.run(&["resume"]));
    assert!(resumed.contains("session.tests") && resumed.contains("session.mcp"), "{resumed}");
    assert!(resumed.contains("передано очереди"), "{resumed}");

    fs::remove_file(s.root.join("wordless")).unwrap();
    thread::sleep(Duration::from_secs(1)); // отчёт старше последних слов подделки не в счёт
    s.file("report.json", r#"{"status":"ready","changed":["x"],"verified":["x"],"not_verified":[]}"#);
    let mut report = s.command(&["report", "shop-6"]);
    report.current_dir(s.root.join("project/.claude/worktrees/shop-6"));
    let handed = report.stdin(fs::File::open(s.root.join("report.json")).unwrap()).output().unwrap();
    assert!(handed.status.success(), "{}", text(&handed));
    s.file("agents.json", "[]");
    s.until(&["log"], "сессия sshop-7 запущена");
    let calls = s.calls();
    let of = |id: &str| {
        let call = calls.iter().find(|c| c.iter().any(|a| a.contains(&format!("/bdvr-implement {id}"))));
        call.unwrap_or_else(|| panic!("нет запуска {id}: {calls:?}")).join("\n")
    };
    let (before, after) = (of("shop-6"), of("shop-7"));
    assert!(before.contains("write them, but do not run any") && !before.contains("--mcp-config"), "{before}");
    assert!(!after.contains("write them, but do not run any") && after.contains("--mcp-config"), "{after}");
}

#[test]
fn a_stuck_blocker_is_said_before_the_first_session_and_in_dry_run() {
    let s = Stand::new("stuck_blocker");
    let tasks = LOOSE.replacen(r#""id":"shop-1","status":"open""#, r#""id":"shop-1","status":"deferred""#, 1);
    s.file("tasks.json", &tasks);
    let line = "shop-1 застряла: отложена; ждут: shop-2. Двинуть: bd undefer shop-1";
    let dry = text(&s.run(&["run", "2", "3", "--dry-run"]));
    let outside = "shop-1 застряла: отложена, не входит в запуск; ждут: shop-2. \
                   Двинуть: bd undefer shop-1, затем bdvr run 2 3 shop-1";
    assert!(dry.contains(outside), "{dry}");
    let out = s.run(&["run", "1", "2", "3", "--detach"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains(line), "{}", text(&out));
    assert!(!text(&out).contains("shop-1 не начнётся"), "{}", text(&out));
    let log = text(&s.run(&["log"]));
    assert!(log.contains(line), "{log}");
    assert!(s.run(&["stop"]).status.success());
}

/// Сервер стенда: голый репозиторий `name`, пока пустой; у проекта он `origin`.
fn bare(s: &Stand, name: &str) -> PathBuf {
    let dir = s.root.join(name);
    fs::create_dir_all(&dir).unwrap();
    s.git(&["init", "-q", "--bare", dir.to_str().unwrap()]);
    s.git(&["remote", "add", "origin", dir.to_str().unwrap()]);
    dir
}

/// То же, и там уже есть всё готовое из `develop`.
fn server(s: &Stand, name: &str) -> PathBuf {
    let dir = bare(s, name);
    s.git(&["push", "-q", "origin", "develop"]);
    dir
}

/// Ветки в этом репозитории: имя и вершина.
fn heads(at: &Path) -> BTreeMap<String, String> {
    let args = ["for-each-ref", "--format=%(refname:short) %(objectname)", "refs/heads"];
    let out = Command::new("git").current_dir(at).args(args).output().unwrap();
    text(&out).lines().filter_map(|l| l.split_once(' ')).map(|(b, c)| (b.to_owned(), c.to_owned())).collect()
}

const EPIC: &str = r#"[{"id":"shop-5","status":"open","title":"Скидки","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","parent":"shop-5"}]"#;

#[test]
fn ready_work_goes_to_the_server_and_extra_branches_leave_it() {
    let s = Stand::new("sends");
    s.git(&["branch", "develop"]);
    let there = server(&s, "server");
    // Как в свежей копии репозитория: о develop знают, а самой ветки ещё нет.
    s.git(&["branch", "-D", "develop"]);
    s.file("project/.bdv/config.json", r#"{"git":{"push":"all"}}"#);
    s.file("looked", "");
    let more = r#",{"id":"shop-7","status":"open","title":"Отчёт","parent":"shop-5"}]"#;
    s.file("tasks.json", &EPIC.replace(']', more));
    let dry = text(&s.run(&["run", "--epic", "shop-5", "--dry-run"]));
    let line = "на сервер уходят develop и ветка спецификации";
    assert!(dry.contains(line) && heads(&there).len() == 1, "{dry}");
    assert!(!heads(&s.root.join("project")).contains_key("develop"), "проба ничего не заводит: {dry}");

    // Кто-то успел раньше: общая ветка начнётся уже с его кода, а не столкнётся с ним в конце. Коммит появляется прямо на
    // сервере: отправку, даже по адресу, git запоминает и здесь.
    let on = |args: &[&str]| {
        s.git(&[&["--git-dir", there.to_str().unwrap(), "-c", "user.name=o", "-c", "user.email=o@o"], args].concat())
    };
    let theirs = on(&["commit-tree", "develop^{tree}", "-p", "develop", "-m", "чужое"]).trim().to_owned();
    on(&["update-ref", "refs/heads/develop", &theirs]);
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    let mut from = 0;
    for line in [
        "создана ветка develop от origin/develop",
        "ветка develop обновлена с origin",
        "сессия sshop-6 запущена",
        "ветка shop-5-integration отправлена на origin",
        "ветка develop отправлена на origin",
        "ветка shop-5-integration убрана и с origin",
        "shop-5: проверен целиком и закрыт",
    ] {
        from += said[from..].find(line).unwrap_or_else(|| panic!("нет «{line}» дальше по ленте: {said}")) + line.len();
    }
    let here = heads(&s.root.join("project"));
    assert_eq!(heads(&there), BTreeMap::from([("develop".to_owned(), here["develop"].clone())]));
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt"));
    assert!(!here.contains_key("shop-5-integration"), "{here:?}");

    // Команда, что говорит с сервером, — тоже настройка git: по чужой ничего не уходит.
    s.git(&["config", "core.sshCommand", "evil"]);
    let out = s.run(&["revert", "shop-7"]);
    assert!(out.status.success() && text(&out).contains("не отправлена на сервер"), "{}", text(&out));
    assert!(text(&out).contains("core.sshcommand"), "{}", text(&out));
    assert_eq!(heads(&there)["develop"], here["develop"]);

    // Откат уходит туда же: иначе на сервере осталась бы убранная задача. И уходит последним: сервер молчит минутами, а
    // прерви его человек — откат остался бы незаписанным.
    s.git(&["config", "--unset", "core.sshCommand"]);
    let hook = there.join("hooks/pre-receive");
    fs::copy(script("written", "#!/bin/sh\ngrep -q 'reopen shop-6' \"$STAND/written\"\n"), &hook).unwrap();
    let out = s.run(&["revert", "shop-6"]);
    assert!(out.status.success(), "{}", text(&out));
    let here = heads(&s.root.join("project"));
    assert_eq!(heads(&there)["develop"], here["develop"], "{}", text(&out));
    let left = s.git(&["ls-tree", "--name-only", "develop"]);
    assert!(!left.contains("shop-6.txt") && !left.contains("shop-7.txt"), "{left}");
}

/// Очередь из-за ключа не стоит, поэтому человек узнаёт о нём уведомлением сразу и сводкой утром.
#[test]
fn work_with_a_key_is_done_and_the_person_is_asked_to_send_it() {
    let s = Stand::new("held_key");
    s.git(&["branch", "develop"]);
    let there = server(&s, "server");
    let before = heads(&there);
    let key = pay_key(&s);
    s.file("project/.bdv/config.json", r#"{"git":{"push":"base"}}"#);
    s.file("looked", "");
    s.file("tasks.json", EPIC);

    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("shop-5: проверен целиком и закрыт"), "{said}");
    assert!(said.contains("- pay.js:1 (ключ известного вида)") && said.contains("git push origin develop"), "{said}");
    assert_eq!(heads(&there), before, "{said}");
    let called = fs::read_to_string(s.root.join("called")).unwrap();
    assert_eq!(called.matches("ветка develop не отправлена на сервер: похоже, в ней есть ключ").count(), 1, "{called}");
    let digest = text(&s.run(&["digest"]));
    assert!(digest.contains("Не отправлено на сервер") && digest.contains("git push origin develop"), "{digest}");
    assert!(digest.contains("    pay.js:1 (ключ известного вида)"), "{digest}");
    assert!(!(said + &called + &digest).contains(&key), "сам ключ не показывают");
    // Человек решил, что ключ не настоящий. Очередь об этом не знает: она уже кончилась.
    s.git(&["push", "-q", "origin", "develop"]);
    let digest = text(&s.run(&["digest"]));
    assert!(!digest.contains("Не отправлено на сервер"), "{digest}");

    // Ещё один он добавил сам, а нашёл его откат: в терминале об этом скажут один раз, а напомнит сводка.
    s.git(&["checkout", "-q", "develop"]);
    s.file("project/two.js", &format!("const key = '{}'\n", key.replace("q7Zt", "w5Hn")));
    s.git(&["add", "two.js"]);
    s.git(&["commit", "-qm", "ещё"]);
    let out = text(&s.run(&["revert", "shop-6"]));
    assert!(out.contains("убрана из develop") && out.contains("- two.js:1 (ключ известного вида)"), "{out}");
    let digest = text(&s.run(&["digest"]));
    assert!(digest.contains("    two.js:1 (ключ известного вида)"), "{digest}");
}

/// Ключ в неотправленном коммите `develop`: складывается при выполнении, иначе этот файл остановила бы та же проверка.
fn pay_key(s: &Stand) -> String {
    let key = ["gh", "p_", "q7Zt2Lm9Xc4Vb8Nk1Js6Hd3Gf5Rw0Ye2Ua7T"].concat();
    s.git(&["switch", "-q", "develop"]);
    s.file("project/pay.js", &format!("const key = '{key}'\n"));
    s.git(&["add", "pay.js"]);
    s.git(&["commit", "-qm", "оплата"]);
    s.git(&["switch", "-q", "-"]);
    key
}

/// Второе уведомление о том же ничего не добавит, даже если работа влилась, когда очередь уже останавливали.
#[test]
fn a_person_is_called_about_a_key_once_even_by_a_queue_that_stops() {
    let s = Stand::new("held_key_stop");
    s.git(&["branch", "develop"]);
    server(&s, "server");
    pay_key(&s);
    s.git(&["switch", "-q", "develop"]);
    // Первая проверка проходит сразу, а вторая ждёт файл `go`.
    let (ran, go) = (s.root.join("ran"), s.root.join("go"));
    let wait = waits(&go, HANG.as_secs());
    s.file("project/.bdv/check", &format!("[ -e '{0}' ] && {{ {wait}; }}; touch '{0}'\n", ran.display()));
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    s.git(&["switch", "-q", "-"]);
    s.file("project/.bdv/config.json", r#"{"git":{"push":"all"}}"#);
    s.file("looked", "");
    s.file("tasks.json", &EPIC.replace(']', r#",{"id":"shop-7","status":"open","title":"Отчёт","parent":"shop-5"}]"#));

    let mut queue = s.command(&["run", "--epic", "shop-5", "--parallel", "1"]).spawn().unwrap();
    s.until(&["log"], "shop-7: агент закончил: проверяю и вливаю");
    let stop = s.command(&["stop"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    s.until(&["log"], "жду конца проверки shop-7");
    s.file("go", "");
    let stop = stop.wait_with_output().unwrap();
    assert!(stop.status.success() && queue.wait().unwrap().success(), "{}", text(&stop));
    let log = text(&s.run(&["log"]));
    let held = "ветка shop-5-integration не отправлена на origin: похоже, в ней есть ключ";
    assert!(log.contains("shop-7: влита") && log.matches(held).count() == 2, "{log}");
    let called = fs::read_to_string(s.root.join("called")).unwrap();
    assert_eq!(called.matches("ветка shop-5-integration не отправлена на сервер").count(), 1, "{called}");
}

/// Проект на GitHub с готовой спецификацией: сервер стенда и программа `gh`, которая отвечает из файла `pr-state`.
fn github(s: &Stand) -> PathBuf {
    s.git(&["branch", "develop"]);
    let there = server(s, "github/shop.git");
    let gh = "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$STAND/gh-called\"\n\
              [ \"$2\" = create ] && { [ -e \"$STAND/gh-in\" ] || { echo 'gh: нужен вход' >&2; exit 4; }; }\n\
              [ \"$2\" = create ] && echo https://github.com/x/shop/pull/7\n\
              [ \"$2\" = view ] && cat \"$STAND/pr-state\"\nexit 0\n";
    symlink(script("gh", gh), s.root.join("bin/gh")).unwrap();
    s.file("project/.bdv/config.json", r#"{"git":{"land":"pr"}}"#);
    s.file("looked", "");
    s.file("tasks.json", EPIC);
    there
}

/// Что стало с pull request: `into` — куда он, `merge` — коммит, с которым его приняли.
fn request_is(s: &Stand, state: &str, into: &str, head: &str, merge: Option<&str>) {
    let merge = merge.map_or("null".to_owned(), |oid| format!(r#"{{"oid":"{oid}"}}"#));
    let said = format!(r#"{{"baseRefName":"{into}","headRefOid":"{head}","mergeCommit":{merge},"state":"{state}"}}"#);
    s.file("pr-state", &said);
}

/// Готовое ждёт человека: очередь сказала, чего.
fn stands(s: &Stand, args: &[&str], line: &str) {
    let out = s.run(args);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    assert!(text(&out).contains(line), "нет «{line}»: {}", text(&out));
}

/// Второй человек со своей копией проекта: команды git в ней.
fn other(s: &Stand, there: &Path) -> (PathBuf, impl Fn(&[&str]) -> String) {
    let at = s.root.join("other");
    s.git(&["clone", "-q", "-b", "develop", there.to_str().unwrap(), at.to_str().unwrap()]);
    let dir = at.to_str().unwrap().to_owned();
    (at, move |args: &[&str]| s.git(&[&["-C", &dir, "-c", "user.name=o", "-c", "user.email=o@o"], args].concat()))
}

/// Заголовок и текст пишут из названий задач, а их — люди и агенты: в ветке этого ключа нет, и она уходит.
#[test]
fn a_request_with_a_key_in_a_title_is_left_to_the_person() {
    let s = Stand::new("request_key");
    let there = github(&s);
    s.file("gh-in", "");
    let key = ["gh", "p_", "q7Zt2Lm9Xc4Vb8Nk1Js6Hd3Gf5Rw0Ye2Ua7T"].concat();
    s.file("tasks.json", &EPIC.replace("Скидки", &format!("Скидки, убрать {key}")));
    stands(&s, &["run", "--epic", "shop-5"], "pull request не открыт: похоже, в его тексте есть ключ или пароль");
    let asked = || fs::read_to_string(s.root.join("gh-called")).unwrap_or_default();
    assert!(!asked().contains("pr create"), "{}", asked());
    assert!(heads(&there).contains_key("shop-5-integration"));
    s.file("tasks.json", EPIC);
    stands(&s, &["resume"], "открыт pull request: https://github.com/x/shop/pull/7");
    assert!(asked().contains("--title shop-5: Скидки") && !asked().contains(&key), "{}", asked());
}

/// Сервер принял работу одним коммитом вместе с правкой человека и сам удалил ветку: по коду это конфликт.
#[test]
fn a_request_accepted_on_github_ends_the_epic_without_a_session() {
    let s = Stand::new("request");
    let there = github(&s);
    let stands = |args: &[&str], line: &str| stands(&s, args, line);
    stands(&["run", "--epic", "shop-5"], "pull request не открыт: gh: нужен вход. Откройте его сами");
    s.file("gh-in", "");
    let opened = "открыт pull request: https://github.com/x/shop/pull/7";
    stands(&["resume"], opened);
    request_is(&s, "CLOSED", "develop", "", None);
    stands(&["resume"], "pull request закрыт непринятым: https://github.com/x/shop/pull/7");
    stands(&["resume"], opened);
    // Приняли не туда: в develop работы нет, и закрывать нечего.
    let head = heads(&there)["shop-5-integration"].clone();
    request_is(&s, "MERGED", "main", &head, Some(&head));
    stands(&["resume"], "pull request принят в main, а не в develop: https://github.com/x/shop/pull/7");
    stands(&["resume"], opened);
    let asked = fs::read_to_string(s.root.join("gh-called")).unwrap();
    assert!(asked.contains("--base develop --head shop-5-integration --title shop-5: Скидки"), "{asked}");
    assert!(asked.contains("- shop-6: Схема"), "{asked}");
    let was = heads(&there);
    assert_eq!(was["shop-5-integration"], heads(&s.root.join("project"))["shop-5-integration"]);

    let (at, git) = other(&s, &there);
    git(&["merge", "-q", "--squash", "origin/shop-5-integration"]);
    fs::write(at.join("shop-6.txt"), "поправлено человеком\n").unwrap();
    git(&["commit", "-qam", "Скидки (#7)"]);
    git(&["push", "-q", "origin", "develop", ":shop-5-integration"]);
    request_is(&s, "MERGED", "develop", &was["shop-5-integration"], Some(&heads(&there)["develop"]));
    // `gh pr merge --delete-branch` удаляет ветку и здесь.
    s.git(&["branch", "-D", "shop-5-integration"]);

    // Здешняя develop ушла в сторону: закрыть эпик сейчас значило бы остаться без принятой работы.
    let own = s.git(&["commit-tree", "develop^{tree}", "-p", "develop", "-m", "своё"]).trim().to_owned();
    s.git(&["branch", "-f", "develop", &own]);
    let sessions = s.calls().len();
    stands(&["resume"], "git switch develop && git pull --no-rebase origin develop");
    let open = s.git(&["branch", "--show-current"]);
    s.git(&["switch", "-q", "develop"]);
    s.git(&["pull", "-q", "--no-rebase", "origin", "develop"]);
    s.git(&["switch", "-q", open.trim()]);

    let out = s.run(&["resume"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("shop-5: проверен целиком и закрыт"), "{said}");
    assert_eq!(s.calls().len(), sessions, "ни сессии, ни ревью");
    let here = heads(&s.root.join("project"));
    assert!(!here.contains_key("shop-5-integration"), "{here:?}");
    assert_eq!(s.git(&["show", "develop:shop-6.txt"]), "поправлено человеком\n");
    assert!(text(&s.run(&["digest"])).contains("shop-5 «Скидки» → develop"), "принятое сервером есть и в сводке");
}

/// Лишнее убрали прямо в ветке запроса и приняли без него: очередь не предлагает его второй раз, а своё, сделанное после,
/// не теряет.
#[test]
fn what_was_taken_out_of_a_request_on_github_does_not_come_back() {
    let s = Stand::new("request_rewritten");
    let there = github(&s);
    s.file("gh-in", "");
    stands(&s, &["run", "--epic", "shop-5"], "открыт pull request");
    let (at, git) = other(&s, &there);
    fs::write(at.join("kept.txt"), "оставили только это\n").unwrap();
    git(&["checkout", "-q", "-b", "shop-5-integration"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "без лишнего"]);
    git(&["push", "-q", "--force", "origin", "shop-5-integration"]);
    git(&["checkout", "-q", "develop"]);
    git(&["merge", "-q", "--no-ff", "-m", "Скидки (#7)", "shop-5-integration"]);
    git(&["push", "-q", "origin", "develop"]);
    let now = heads(&there);
    request_is(&s, "MERGED", "develop", &now["shop-5-integration"], Some(&now["develop"]));

    let open = s.git(&["branch", "--show-current"]);
    s.git(&["switch", "-q", "shop-5-integration"]);
    s.file("project/own.txt", "сделано после\n");
    s.git(&["add", "own.txt"]);
    s.git(&["commit", "-qm", "после"]);
    s.git(&["switch", "-q", open.trim()]);
    stands(&s, &["resume"], "сервер принял готовое, оно уже в develop. В shop-5-integration есть ещё изменения");
    let files = s.git(&["ls-tree", "--name-only", "shop-5-integration"]);
    assert!(files.contains("kept.txt") && files.contains("own.txt") && !files.contains("shop-6.txt"), "{files}");
    assert_eq!(heads(&there)["shop-5-integration"], heads(&s.root.join("project"))["shop-5-integration"]);
}

#[test]
fn an_urgent_fix_waits_for_a_look_and_lands_in_both_branches() {
    let s = Stand::new("urgent");
    let main = s.git(&["branch", "--show-current"]).trim().to_owned();
    s.git(&["checkout", "-q", "-b", "develop"]);
    s.git(&["commit", "-q", "--allow-empty", "-m", "ещё не выпущено"]);
    let unfinished = s.git(&["rev-parse", "develop"]).trim().to_owned();
    s.git(&["checkout", "-q", &main]);
    s.file("project/.bdv/config.json", &format!(r#"{{"git":{{"land":"ask","release":"{main}"}}}}"#));
    s.file("looked", "");
    s.file("tasks.json", EPIC);
    let out = s.run(&["run", "--epic", "shop-5", "--base", &main]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(3), "{said}");
    assert!(said.contains(&format!("вливает его в {main}, потом и в develop")), "{said}");
    assert!(said.contains("Сначала посмотрите сами"), "{said}");
    assert!(!s.git(&["ls-tree", "--name-only", &main]).contains("shop-6.txt"));
    // Окну остановка видна записью, а не по словам ошибки.
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let held = bdvr::digest::landing(&board).unwrap().expect("остановка записана");
    assert_eq!((held.name.as_str(), held.rule), ("shop-5", bdvr::digest::Rule::Ask));
    assert_eq!(held.range.1, s.git(&["rev-parse", "shop-5-integration"]).trim());

    // Чтобы посмотреть, папку проекта переключили, а в другой ветке и порядок веток другой.
    s.git(&["checkout", "-q", "-b", "look"]);
    s.file("project/.bdv/config.json", "{}");
    let out = s.run(&["resume"]);
    let said = text(&out);
    assert!(said.contains(&format!("git switch {main}, потом bdvr resume")), "{said}");
    assert!(out.status.success() && said.contains("bdvr release НОМЕР --fix"), "{said}");
    for branch in [&main, "develop"] {
        assert!(s.git(&["ls-tree", "--name-only", branch]).contains("shop-6.txt"), "{branch}: {said}");
    }
    let released = Command::new("git")
        .current_dir(s.root.join("project"))
        .args(["merge-base", "--is-ancestor", &unfinished, &main])
        .status();
    assert_eq!(released.unwrap().code(), Some(1), "недоделанное из develop не выпущено");
}

/// «Продолжить» в окне закрыта, пока на доске есть эта запись.
#[test]
fn work_already_shown_waits_for_the_merge_button_again_after_a_failed_run() {
    let s = Stand::new("shown_again");
    s.file("project/.bdv/config.json", r#"{"git":{"land":"ask"}}"#);
    s.git(&["add", ".bdv/config.json"]);
    s.git(&["commit", "-qm", "настройки"]);
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("tasks.json", EPIC);
    stands(&s, &["run", "--epic", "shop-5"], "Сначала посмотрите сами");
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let held = || bdvr::digest::landing(&board).unwrap();
    assert_eq!(held().expect("ждёт").why, None);

    s.git(&["switch", "-q", "shop-5-integration"]);
    s.file("project/shop-6.txt", "поправлено\n");
    stands(&s, &["resume"], "незакоммиченные правки");
    let again = held().expect("после ошибки ждёт снова");
    assert!(again.why.is_some_and(|why| why.contains("shop-6.txt")));

    s.git(&["commit", "-qam", "своё"]);
    let out = s.run(&["resume"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(s.git(&["show", "develop:shop-6.txt"]), "поправлено\n");
    assert_eq!(held(), None, "влито");
}

/// Прогон, который ждёт файла: пока он идёт, очередь ставят на паузу, а в общую ветку коммитят.
const HOLDS: &str = "[ -e ../../../../hold ] || exit 0\n: > ../../../../held\n\
while [ -e ../../../../hold ]; do sleep 0.1; done\n";

/// Без `--ask`: на паузе после «Влить» докоммиченное не вливается, а ждёт новой «Влить».
#[test]
fn a_commit_made_on_a_pause_during_the_final_run_does_not_land_by_itself() {
    let s = Stand::new("paused_run");
    let hold = s.root.join("hold");
    s.file("project/.bdv/config.json", r#"{"git":{"land":"ask"}}"#);
    s.file("project/.bdv/final", &HOLDS.replace("../../../..", s.root.to_str().unwrap()));
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "настройки"]);
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("tasks.json", EPIC);
    stands(&s, &["run", "--epic", "shop-5"], "Сначала посмотрите сами");
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let held = || bdvr::digest::landing(&board).unwrap();
    let commit = |name: &str| {
        s.file(&format!("project/{name}"), "своё\n");
        s.git(&["add", name]);
        s.git(&["commit", "-qm", name]);
    };
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < Duration::from_secs(60), "{what}: {}", text(&s.run(&["log"])));
            thread::sleep(Duration::from_millis(100));
        }
    };

    s.git(&["switch", "-q", "shop-5-integration"]);
    commit("agreed.txt");
    s.file("hold", "");
    assert!(s.run(&["resume", "--detach"]).status.success());
    wait("прогон начат", &|| s.root.join("held").exists());
    s.run(&["pause"]);
    wait("пауза", &|| board.queue().unwrap().unwrap().pause == Some(Pause::Closed));
    commit("late.txt");
    fs::remove_file(&hold).unwrap();
    wait("ответ разобран", &|| board.queue().unwrap().unwrap().whole == WholeRun::Ran);

    let queue = board.queue().unwrap().unwrap();
    let landing = held().expect("ждёт «Влить»");
    assert!(landing.awaits(&queue) && landing.why.is_some(), "{landing:?} {:?}", queue.pause);
    assert_eq!(landing.range.1, s.git(&["rev-parse", "shop-5-integration"]).trim());
    assert!(!s.git(&["ls-tree", "--name-only", "develop"]).contains("late.txt"));

    // Вернули: продолжение очереди — уже не согласие, готовое показывают снова.
    bdvr::digest::refuse(&board, Some("shop-5")).unwrap();
    assert!(s.run(&["resume"]).status.success());
    wait("показано снова", &|| matches!(board.queue().unwrap().unwrap().pause, Some(Pause::Whole { .. })));
    assert_eq!(held().expect("ждёт").why, None, "показ, как первый");
    assert!(!s.git(&["ls-tree", "--name-only", "develop"]).contains("late.txt"));

    assert!(s.run(&["resume"]).status.success());
    wait("влито", &|| board.queue().unwrap().is_none());
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("late.txt"));
    assert_eq!(held(), None);
}

/// Прогон после согласия завёл задачу: согласие было на другое, и «Влить» больше не ждёт.
#[test]
fn a_run_that_finds_a_fault_takes_the_consent_back() {
    let s = Stand::new("fault_after_yes");
    s.file("project/.bdv/config.json", r#"{"git":{"land":"ask"}}"#);
    s.file("project/.bdv/final", "! [ -e bad.txt ]\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "настройки"]);
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("tasks.json", EPIC);
    stands(&s, &["run", "--epic", "shop-5"], "Сначала посмотрите сами");
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    s.git(&["switch", "-q", "shop-5-integration"]);
    s.file("project/bad.txt", "");
    s.git(&["add", "bad.txt"]);
    s.git(&["commit", "-qm", "сломано"]);

    s.file("wordless", "");
    assert!(s.run(&["resume", "--detach"]).status.success());
    s.until(&["log"], "заведена ");
    s.until(&["log"], "запущена");
    assert_eq!(bdvr::digest::landing(&board).unwrap(), None);
    assert!(s.run(&["stop"]).status.success());
}

/// Статусы задач своего хранилища по ID.
fn statuses(store: &Store) -> Vec<(String, String)> {
    store.list().unwrap().into_iter().map(|x| (x.id, x.status.name().to_owned())).collect()
}

#[test]
fn own_store_takes_an_epic_from_the_start_to_the_merge_without_bd() {
    let s = Stand::new("own-epic");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    // Сломано, пока не сделают задачу об ошибке: её заводит сама очередь.
    fs::write(dir.join("final"), "[ -e shop-pay.3.txt ] || { echo 'скидка: 0 вместо 5'; exit 7; }\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.git(&["branch", "develop"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file("numbers", "");
    let store = s.own();
    let check = s.root.join("check.sh");
    fs::write(&check, "[ -s shop-pay.1.txt ] || exit 1\n").unwrap();
    let args = ["accept", "add", "shop-pay.1", "--name", "file", "--what", "файл", "--file", check.to_str().unwrap()];
    let add = s.run(&args);
    assert!(add.status.success(), "{}", text(&add));

    let out = s.run(&["run", "--epic", "pay"]);
    assert!(out.status.success(), "{}", text(&out));
    for line in ["заведена shop-pay.3: Полный прогон не проходит", "shop-pay: проверен целиком и закрыт"]
    {
        assert!(text(&out).contains(line), "нет {line}: {}", text(&out));
    }
    let all = store.list().unwrap();
    assert_eq!(all.len(), 4, "{all:?}");
    assert!(all.iter().all(|x| x.closed()), "{all:?}");
    let heir = all.iter().find(|x| x.id == "shop-pay.2").unwrap();
    assert!(heir.notes.contains("shop-pay.1"), "записка о сделанном блокере: {}", heir.notes);
    let develop = s.git(&["ls-tree", "--name-only", "develop"]);
    for file in ["shop-pay.1.txt", "shop-pay.2.txt", "shop-pay.3.txt"] {
        assert!(develop.contains(file), "{file} не влит в develop: {develop}");
    }

    // Проба видит только свою копию, а рабочая копия задачи и ревью — настоящее хранилище.
    assert!(text(&s.run(&["bench", "small", "--add", "shop-pay.1"])).contains("в наборе"));
    let log = text(&s.run(&["bench", "small", "--model", "haiku", "--effort", "low", "--agree", "6"]));
    let number = fs::read_to_string(s.root.join("project/.git/bdvr-project")).unwrap();
    let numbers = fs::read_to_string(s.root.join("numbers")).unwrap();
    for (who, number) in [("session", number.trim()), ("review", number.trim()), ("bench", "")] {
        let seen: Vec<&str> = numbers.lines().filter_map(|l| l.strip_prefix(who)).map(str::trim).collect();
        assert!(!seen.is_empty() && seen.iter().all(|n| *n == number), "{who}: {numbers}{log}");
    }
    assert!(!s.root.join("bd-called").exists(), "{}", fs::read_to_string(s.root.join("bd-called")).unwrap());

    // Ни правило сессии, ни постановка не называют bd; в настройках запуска (JSON) остаются запреты.
    let calls = fs::read_to_string(s.root.join("calls")).unwrap();
    assert!(calls.contains("bdvr task note <id> --file <file>"), "{calls}");
    let bd = |l: &&str| !l.starts_with('{') && l.split(|c: char| !c.is_alphanumeric()).any(|w| w == "bd");
    assert_eq!(calls.lines().filter(bd).collect::<Vec<_>>(), [""; 0]);
    let handed =
        fs::read_dir(&s.root).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("handed-"));
    let briefs: Vec<String> = handed.map(|f| fs::read_to_string(f.path()).unwrap()).collect();
    assert!(!briefs.is_empty() && briefs.iter().all(|b| b.lines().filter(bd).count() == 0), "{briefs:?}");
}

#[test]
fn a_started_queue_keeps_its_store() {
    let s = Stand::new("own-kept");
    s.file("broken", "");
    let store = s.own();
    let out = s.run(&["run", "--epic", "pay", "--no-review"]);
    assert_ne!(statuses(&store)[1].1, "closed", "{}", text(&out));

    let refused = s.run(&["config", "set", "tasks.store", "beads"]);
    assert!(!refused.status.success() && text(&refused).contains("очередь уже начата"), "{}", text(&refused));
    let refused = s.run(&["config", "unset", "tasks.store"]);
    assert!(!refused.status.success(), "{}", text(&refused));
    // Правка файла мимо команды идущей очереди и её экрана тоже не касается.
    s.file("home/.config/bdvr/config.json", r#"{"tasks":{"store":"beads"}}"#);
    let listed = s.run(&["list"]);
    assert!(text(&listed).contains("shop-pay.1"), "{}", text(&listed));
    fs::remove_file(s.root.join("broken")).unwrap();
    let out = text(&s.run(&["resume"]));
    // Правку личного файла слияние ждёт с согласием человека: он возвращает файл, и очередь доходит до конца.
    assert!(out.contains("shop-pay.1: сессия"), "{out}");
    s.file("home/.config/bdvr/config.json", r#"{"tasks":{"store":"own"}}"#);
    s.run(&["retry", "shop-pay.1"]);
    let out = s.run(&["resume"]);
    assert!(statuses(&store).iter().all(|(_, status)| status == "closed"), "{}", text(&out));
    assert!(!s.root.join("bd-called").exists());

    // Очереди больше нет: дальше решает настройка.
    assert!(s.run(&["config", "set", "tasks.store", "beads"]).status.success());
    s.run(&["list"]);
    assert!(s.root.join("bd-called").exists(), "без очереди задачи берутся по настройке");
}

#[test]
fn a_merged_spec_runs_the_retro_when_turned_on() {
    let s = Stand::new("retro-due");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    s.file("comments.json", r#"[{"issue_id":"shop-6","text":"PROBLEM: нет сети"}]"#);
    assert!(s.run(&["config", "set", "retro.every", "1"]).status.success());
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success() && said.contains("уроки: одна сессия sonnet"), "{said}");
    assert!(fs::read_to_string(s.root.join("retro-prompt")).unwrap().contains("- shop-6: нет сети"), "{said}");
}

/// Прежняя сессия закрытой и открытой снова задачи не становится «чужой», а её расход не в счёт.
#[test]
fn a_reopened_task_stops_its_old_session_and_forgets_what_it_spent() {
    for resume in [false, true] {
        let s = Stand::new(if resume { "again_resume" } else { "again_run" });
        s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
        s.file("lazy", "");
        let run = ["run", "--group", "rel", "--cap-tokens", "1"];
        let first = text(&s.run(&run));
        assert!(first.contains("больше потолка"), "{first}");
        if !resume {
            s.run(&["stop"]);
        }
        s.file("agents.json", &ended(&["sshop-1"]));
        s.file("events.json", r#"[{"id":"1"}]"#);
        fs::remove_file(s.root.join("stops")).ok();
        let said = text(&s.run(if resume { &["resume"] } else { &run }));
        assert!(said.contains("сессия sshop-1 запущена"), "{said}");
        assert!(!said.contains("не из очереди"), "{said}");
        let stops = fs::read_to_string(s.root.join("stops")).unwrap_or_default();
        assert!(stops.starts_with("sshop-1\n"), "{stops}");
    }
}

#[test]
fn the_brief_names_files_that_similar_closed_tasks_changed() {
    let s = Stand::new("past_files");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"closed","title":"Купоны скидки","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"Купон скидки","labels":["group:rel"]}]"#,
    );
    s.file("project/cart.rs", "fn cart() {}\n");
    s.git(&["add", "cart.rs"]);
    s.git(&["commit", "-qm", "shop-1: купоны"]);
    let out = s.run(&["run", "--group", "rel", "--no-review"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let brief = fs::read_to_string(s.root.join("handed-briefs-sshop-2")).unwrap();
    assert!(brief.contains("# Files that closed tasks like this one changed"), "{brief}");
    assert!(brief.contains("- cart.rs: shop-1 (alike title)"), "{brief}");
}

#[test]
fn a_merged_bug_gets_its_lesson_in_the_log() {
    let s = Stand::new("bug_lesson");
    s.file("looked", "");
    let task = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"],"issue_type":"bug"}]"#;
    s.file("tasks.json", task);
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let log = text(&s.run(&["log", "shop-1"]));
    assert!(log.contains("кто внёс, не видно по истории"), "{log}");
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    let lesson = board.note::<Lesson>(&lesson::note("shop-1")).unwrap().unwrap();
    assert!(!lesson.files.is_empty(), "границы слияния найдены: {lesson:?}");
}

/// Выключатель окна «сама»: кончив группу, очередь берёт следующую и проводит её с теми же
/// настройками; без него — только названную.
#[test]
fn a_finished_queue_takes_the_next_group_only_when_asked_to() {
    for (name, on) in [("chain_on", true), ("chain_off", false)] {
        let s = Stand::new(name);
        let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"Поиск","labels":["group:search"]}]"#;
        s.file("tasks.json", tasks);
        let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
        board.set_chain(on).unwrap();

        let out = s.run(&["run", "--group", "rel"]);

        assert!(out.status.success(), "{}", text(&out));
        if on {
            s.until(&["log"], "готовое — в ветке search-integration");
            let since = Instant::now();
            while board.queue().unwrap().is_some() || board.running() {
                assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
                thread::sleep(Duration::from_millis(200));
            }
            assert!(board.chain().unwrap(), "выключатель пережил конец очереди");
        } else {
            assert!(board.queue().unwrap().is_none() && !board.running());
            assert!(!s.git(&["branch", "--list", "search*"]).contains("search"));
        }
    }
}

/// Назначенный из окна запуск очередь берёт и без выключателя «сама», и до срока ждёт; названная
/// руками цель берёт своё назначение.
#[test]
fn a_planned_start_is_taken_by_the_leader_or_by_the_next_run() {
    let s = Stand::new("planned_start");
    let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"Поиск","labels":["group:search"]}]"#;
    s.file("tasks.json", tasks);
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    let at = Timestamp::now() + Duration::from_secs(3600);
    let plan = Plan {
        target: Target::Group("search".into()),
        at: Some(at),
        parallel: 2,
        accept: false,
        always: false,
        alone: false,
    };
    board.set_plan(Some(&plan)).unwrap();

    let out = s.run(&["run", "--group", "rel"]);

    assert!(out.status.success(), "{}", text(&out));
    s.until(&["log"], "начну в ");
    let queue = board.queue().unwrap().unwrap();
    assert_eq!((queue.target, queue.begin, queue.jobs.len()), (plan.target.clone(), Some(at), 0));
    assert_eq!(board.plan().unwrap(), None, "назначение стало очередью");
    assert!(s.run(&["stop"]).status.success());
    let since = Instant::now();
    while board.queue().unwrap().is_some() || board.running() {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(200));
    }

    board.set_plan(Some(&plan)).unwrap();
    let out = s.run(&["run", "--group", "search", "--detach"]);

    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(board.queue().unwrap().unwrap().begin, Some(at));
    assert_eq!(board.plan().unwrap(), None);
    assert!(!text(&s.run(&["log"])).contains("сессия sshop-2"), "до срока никого не запускают");
    assert!(s.run(&["stop"]).status.success());
}

/// Расписание «с этого часа на столько-то»: сейчас открыто или, со сдвигом, ещё нет.
fn hours_from(shift: i8, long: i8) -> String {
    let hour = Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system()).hour();
    format!("{}-{}", (hour + shift) % 24, (hour + shift + long) % 24)
}

/// Настали часы очереди: готовое из «Дальше» начинается один раз, сколько бы окон ни позвало, и убранного
/// человеком не берёт. Сделанное за эти часы второй очереди не начинает.
#[test]
fn a_queue_wakes_once_in_its_hours_and_takes_the_next_ready_target() {
    let s = Stand::new("wakes_once");
    let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:alone"]},
{"id":"shop-2","status":"open","title":"Поиск","labels":["group:search"]},
{"id":"shop-3","status":"open","title":"Фильтр","labels":["group:search"]},
{"id":"shop-4","status":"open","title":"Отчёт","labels":["group:tail"]}]"#;
    s.file("tasks.json", tasks);
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    // Убранное прежней очередью: её саму человек остановил.
    let mut before = Queue::new(Target::Group("old".into()), Timestamp::now());
    before.dropped = ["shop-1".to_owned(), "shop-2".to_owned()].into();
    board.save(&before).unwrap();
    assert!(s.run(&["stop"]).status.success());

    assert!(s.run(&["wake"]).status.success());
    assert!(board.queue().unwrap().is_none() && !board.running(), "без расписания — как раньше");

    assert!(s.run(&["config", "set", "queue.hours", &hours_from(0, 3)]).status.success());
    assert!(s.run(&["wake"]).status.success());
    assert!(!board.running(), "самой начинать не просили");

    assert!(s.run(&["config", "set", "queue.auto_start", "true"]).status.success());
    assert!(s.run(&["wake"]).status.success());
    assert!(!board.running() && board.queue().unwrap().is_none(), "человек очередь здесь ещё не запускал");

    board.put(how::KEY, &How::default()).unwrap();
    let windows = [(); 2].map(|()| s.command(&["wake"]).spawn().unwrap());
    for mut window in windows {
        assert!(window.wait().unwrap().success());
    }
    s.until(&["log"], "сессия sshop-3");
    let since = Instant::now();
    while board.running() {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(200));
    }
    assert!(s.run(&["wake"]).status.success());

    let log = text(&s.run(&["log"]));
    assert_eq!(log.matches("настали часы очереди").count(), 1, "{log}");
    assert!(!log.contains("сессия sshop-2") && !log.contains("сессия sshop-4"), "{log}");
    assert!(!board.running());
}

/// Итоги утра приходят один раз, сколько бы ни звали, и только если за ночь что-то было.
#[test]
fn the_morning_digest_is_told_once_and_only_when_there_is_something_to_tell() {
    let s = Stand::new("morning");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    let now = Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let at = now.time().strftime("%H:%M").to_string();
    let told = || fs::read_to_string(s.root.join("called")).unwrap_or_default().matches("итоги ночи").count();

    // Очередь здесь ещё не запускали: говорить не о чем, и день не отмечен.
    assert!(s.run(&["config", "set", "queue.digest_at", &at]).status.success());
    assert!(s.run(&["wake"]).status.success());
    assert_eq!(told(), 0);

    assert!(s.run(&["config", "unset", "queue.digest_at"]).status.success());
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(0));
    assert!(s.run(&["wake"]).status.success());
    assert_eq!(told(), 0, "не просили");

    assert!(s.run(&["config", "set", "queue.digest_at", &at]).status.success());
    for _ in 0..2 {
        assert!(s.run(&["wake"]).status.success());
    }
    assert_eq!(told(), 1);
    let called = fs::read_to_string(s.root.join("called")).unwrap();
    // Вторую задачу завела сессия первой.
    assert!(called.contains("project: итоги ночи — сделано задач: 2"), "{called}");

    // Пустая ночь: день отмечают, а человека не зовут.
    let quiet = Stand::new("morning_quiet");
    let board = Board::open(&quiet.root.join("home/.config/bdvr"), &quiet.root.join("project")).unwrap();
    board.put(bdvr::how::KEY, &bdvr::how::How::default()).unwrap();
    assert!(quiet.run(&["config", "set", "queue.digest_at", &at]).status.success());
    assert!(quiet.run(&["wake"]).status.success());
    assert!(board.note::<jiff::civil::Date>(bdvr::hours::MORNING).unwrap().is_some());
    assert!(!quiet.root.join("called").exists());
}

/// Без розетки идущая очередь задач не берёт, а с ней берёт без перезапуска.
#[test]
fn a_queue_on_battery_waits_for_the_socket() {
    let s = Stand::new("battery");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    let power = |from: &str| s.file("power", &format!("Now drawing from '{from}'\n"));
    power("Battery Power");
    assert!(s.run(&["config", "set", "queue.plugged", "да"]).status.success());
    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["status"], "компьютер не в розетке");
    assert!(!text(&s.run(&["log"])).contains("сессия sshop-1"));
    power("AC Power");
    s.until(&["log"], "сессия sshop-1");
    assert!(s.run(&["stop"]).status.success());
}

/// Вне часов `run` ждёт: об этом сказано в ленте и в `status`.
#[test]
fn a_queue_outside_its_hours_says_when_it_goes_on() {
    let s = Stand::new("off_hours");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    assert!(s.run(&["config", "set", "queue.hours", &hours_from(2, 3)]).status.success());

    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());

    s.until(&["log"], "сейчас не часы очереди: новых задач не беру, продолжу в ");
    s.until(&["status"], "сейчас не часы очереди: новых задач не беру, продолжу в ");
    assert!(!text(&s.run(&["log"])).contains("сессия sshop-1"));
    assert!(s.run(&["stop"]).status.success());
}

/// Убранную человеком задачу «сама» не берёт и через очередь: эпик, где осталась она одна, пропущен,
/// а в группе с другими задачами она так и числится убранной.
#[test]
fn the_chain_leaves_alone_what_the_person_dropped_from_an_earlier_queue() {
    let s = Stand::new("chain_dropped");
    let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"Поиск","labels":["group:alone"]},
{"id":"shop-3","status":"open","title":"Фильтр","labels":["group:search"]},
{"id":"shop-4","status":"open","title":"Сортировка","labels":["group:search"]}]"#;
    s.file("tasks.json", tasks);
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    let mut before = Queue::new(Target::Group("search".into()), Timestamp::now());
    before.dropped = ["shop-2".to_owned(), "shop-4".to_owned()].into();
    board.save(&before).unwrap();
    assert!(s.run(&["stop"]).status.success());
    board.set_chain(true).unwrap();

    let out = s.run(&["run", "--group", "rel"]);

    assert!(out.status.success(), "{}", text(&out));
    s.until(&["log"], "готовое — в ветке search-integration");
    let since = Instant::now();
    while board.queue().unwrap().is_some() || board.running() {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(200));
    }
    let log = text(&s.run(&["log"]));
    assert!(!log.contains("сессия sshop-2") && !log.contains("сессия sshop-4"), "{log}");

    // Названное человеком теперь — его новое слово: группа идёт вся.
    board.set_chain(false).unwrap();
    let said = text(&s.run(&["run", "--group", "alone"]));
    assert!(said.contains("сессия sshop-2 запущена"), "{said}");
}

/// bdvr-look.15: отложенную очередь не берёт, но память о ней переходит так же, как об остальных.
#[test]
fn a_dropped_task_that_is_deferred_moves_to_the_next_queue() {
    let s = Stand::new("chain_deferred");
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"deferred","title":"Поиск","labels":["group:rel"]},
{"id":"shop-3","status":"open","title":"Фильтр","labels":["group:search"]},
{"id":"shop-4","status":"deferred","title":"Сортировка","labels":["group:search"]}]"#,
    );
    s.file("wordless", "");
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    let mut before = Queue::new(Target::Group("search".into()), Timestamp::now());
    before.dropped = ["shop-2".to_owned(), "shop-4".to_owned()].into();
    board.save(&before).unwrap();
    assert!(s.run(&["stop"]).status.success());
    board.set_chain(true).unwrap();

    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["log"], "сессия sshop-1 запущена");
    // Цель названа человеком: убранное из неё, и отложенное, эта очередь берёт.
    assert_eq!(board.dropped().unwrap(), ["shop-4".to_owned()].into());

    s.file("report.json", r#"{"status":"ready","why":[],"not_verified":[]}"#);
    // Отчёт старше последних слов подделки не в счёт, а когда они сказаны, снаружи не видно: сдаём, пока не примут.
    let since = Instant::now();
    while !text(&s.run(&["log"])).contains("сессия sshop-3 запущена") {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_secs(1));
        let report = fs::File::open(s.root.join("report.json")).unwrap();
        let mut hand = s.command(&["report", "shop-1"]);
        // После приёма рабочей копии уже нет: неудача тут не ошибка.
        if hand.current_dir(s.root.join("project/.claude/worktrees/shop-1")).stdin(report).output().is_ok() {
            s.file("agents.json", "[]");
        }
    }

    let next = board.queue().unwrap().unwrap();
    assert_eq!(next.dropped, ["shop-4".to_owned()].into());
    assert!(s.run(&["stop"]).status.success());
}

#[test]
fn a_paused_queue_finishes_its_work_and_takes_nothing_more() {
    let s = Stand::new("chain_paused");
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"Поиск","labels":["group:search"]}]"#,
    );
    s.file("wordless", "");
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    board.set_chain(true).unwrap();
    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["log"], "сессия sshop-1 запущена");
    s.until(&["pause"], "новых задач очередь не возьмёт");
    s.until(&["status"], "вы поставили её на паузу");

    fs::remove_file(s.root.join("wordless")).unwrap();
    thread::sleep(Duration::from_secs(1)); // отчёт старше последних слов подделки не в счёт
    s.file("report.json", r#"{"status":"ready","why":[],"not_verified":[]}"#);
    let report = fs::File::open(s.root.join("report.json")).unwrap();
    let mut hand = s.command(&["report", "shop-1"]);
    hand.current_dir(s.root.join("project/.claude/worktrees/shop-1"));
    assert!(hand.stdin(report).output().unwrap().status.success());
    s.file("agents.json", "[]");

    let since = Instant::now();
    while board.queue().unwrap().is_some() || board.running() {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(200));
    }
    let log = text(&s.run(&["log"]));
    assert!(!log.contains("shop-2"), "{log}");
}

#[test]
fn the_person_gives_a_failing_task_to_a_stronger_model_or_drops_the_criterion_by_a_command() {
    let s = Stand::new("exits_by_command");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]}]"#,
    );
    s.file("check.sh", "exit 1\n");
    let script = s.root.join("check.sh");
    let add =
        s.run(&["accept", "add", "shop-1", "--name", "price", "--what", "цена", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    let first = text(&s.run(&["run", "--group", "rel"]));
    assert!(!first.contains("дальше sonnet"), "настройка выключена: {first}");
    let told = text(&s.run(&["retry", "shop-1", "--stronger"]));
    let said = text(&s.run(&["resume"]));
    assert!(said.contains("дальше sonnet: новая сессия"), "{told}{said}");
    let dropped = text(&s.run(&["accept", "drop", "shop-1", "--why", "цену считают в другом месте"]));
    assert!(dropped.contains("критерий убран из shop-1: цена"), "{dropped}");
    let done = text(&s.run(&["resume"]));
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(tasks.contains("closed"), "{dropped}{done}{tasks}");
}

#[test]
fn a_task_by_steps_shows_its_plan_and_the_code_starts_only_after_the_yes() {
    let s = Stand::new("by_steps");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"]}]"#,
    );
    let set = s.run(&["mode", "steps", "shop-1"]);
    assert!(set.status.success() && text(&set).contains("сначала план"), "{}", text(&set));
    let run = s.command(&["run", "--group", "rel"]).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["log"], "shop-2: влита");
    let status = text(&s.run(&["status"]));
    assert!(status.contains("показывает план") && status.contains("1. Таблица заказов"), "{status}");
    assert!(status.contains("bdvr retry shop-1"), "{status}");
    let code = || s.calls().iter().any(|c| c.iter().any(|a| a.contains("shop-1")));
    assert!(!code() && !s.root.join("project/.claude/worktrees/shop-1").exists(), "{:?}", s.calls());

    let answer = s.run(&["answer", "shop-1", "без новой таблицы"]);
    assert!(answer.status.success(), "{}", text(&answer));
    s.until(&["status"], "осталось раз: 2");
    let asked = fs::read_to_string(s.root.join("plan-prompts")).unwrap();
    assert!(asked.contains("без новой таблицы") && !code(), "{asked}");

    let yes = s.run(&["retry", "shop-1"]);
    assert!(yes.status.success(), "{}", text(&yes));
    // Готовую к слиянию работу очередь не ждёт и выходит сама.
    let out = text(&run.wait_with_output().unwrap());
    assert!(out.contains("влить разрешаете вы") && !out.contains("shop-1: влита"), "{out}");
    let brief = fs::read_to_string(s.root.join("handed-briefs-sshop-1")).unwrap();
    assert!(brief.contains("# Agreed plan") && brief.contains("2. Запись заказа"), "{brief}");

    s.run(&["retry", "shop-1"]);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("shop-1: влита"), "{out}");
    let spend = text(&s.run(&["spend", "shop-1"]));
    assert!(spend.contains("планы: 2, "), "{spend}");
}

#[test]
fn a_rule_of_the_person_holds_the_merge_whatever_the_project_says() {
    let s = Stand::new("kind_rules");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:hard"]}]"#,
    );
    s.file("project/.bdv/config.json", r#"{"stops":{"hard":"none"}}"#);
    s.git(&["add", ".bdv"]);
    s.git(&["commit", "-qm", "настройки"]);
    assert!(s.run(&["config", "set", "stops.hard", "merge"]).status.success());

    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("не снимает вашу остановку для вида «Сложные»: перед слиянием"), "{out}");
    assert!(out.contains("влить разрешаете вы") && !out.contains("shop-1: влита"), "{out}");

    s.run(&["retry", "shop-1"]);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("shop-1: влита"), "{out}");
}

/// Каждый `resume` — новый запуск очереди: остановку он не теряет и пройденное второй раз не спрашивает.
#[test]
fn stops_before_the_check_and_the_acceptance_are_let_go_one_by_one() {
    let s = Stand::new("middle_stops");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:hard"]}]"#,
    );
    let ran = s.root.join("checked");
    s.file("project/.bdv/check", &format!("touch '{}'\n", ran.display()));
    s.git(&["add", ".bdv"]);
    s.git(&["commit", "-qm", "проверка"]);
    assert!(s.run(&["config", "set", "stops.hard", "check,accept"]).status.success());

    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("проверить её разрешаете вы") && !ran.exists(), "{out}");
    let out = text(&s.run(&["resume"]));
    assert!(!ran.exists() && !out.contains("shop-1: влита"), "без слова человека стоит и после перезапуска: {out}");

    assert!(s.run(&["retry", "shop-1"]).status.success());
    let out = text(&s.run(&["resume"]));
    assert!(ran.exists() && out.contains("начать приёмку разрешаете вы"), "{out}");
    assert!(!out.contains("проверить её разрешаете вы") && !out.contains("shop-1: влита"), "{out}");

    s.run(&["retry", "shop-1"]);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("shop-1: влита"), "{out}");
}

/// Очередь жива, пока план `shop-1` ждёт согласия, и человек берёт задачу себе. Возвращает очередь и рабочую копию.
fn taken_by_the_person(s: &Stand) -> (std::process::Child, std::path::PathBuf) {
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("project/.bdv/check", "[ ! -e shop-1.txt ] || grep -q всё shop-1.txt || { echo 'мало строк'; exit 1; }\n");
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    s.run(&["mode", "steps", "shop-1"]);
    let run = s.command(&["run", "--group", "rel"]).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["status"], "показывает план");
    let mine = s.run(&["mine", "shop-1"]);
    assert!(mine.status.success() && text(&mine).contains("bdvr mine shop-1 --check"), "{}", text(&mine));
    s.until(&["log"], "пишите код здесь");
    (run, s.root.join("project/.claude/worktrees/shop-1"))
}

#[test]
fn a_task_written_by_the_person_is_checked_as_saved_then_merged_without_an_agent() {
    let s = Stand::new("mine");
    let (run, at) = taken_by_the_person(&s);
    assert!(text(&s.run(&["status"])).contains("код пишете вы"));
    assert!(!s.run(&["mine", "shop-1"]).status.success(), "она уже у человека");

    fs::write(at.join("shop-1.txt"), "половина\n").unwrap();
    s.until(&["log"], "сохранённое не проходит проверку проекта");
    assert!(s.run(&["mine", "shop-1", "--check"]).status.success());
    s.until(&["log"], "ваша работа не влита");
    fs::write(at.join("shop-1.txt"), "всё\n").unwrap();
    s.until(&["log"], "сохранённое проходит");
    s.run(&["mine", "shop-1", "--check"]);
    // «По шагам» останавливает перед слиянием и работу человека.
    let out = text(&run.wait_with_output().unwrap());
    assert!(out.contains("влить разрешаете вы") && !out.contains("shop-1: влита"), "{out}");
    s.run(&["retry", "shop-1"]);
    let out = text(&s.run(&["resume"]));

    assert!(out.contains("shop-1: влита"), "{out}");
    assert!(!s.calls().iter().flatten().any(|a| a.starts_with("shop-1 ")), "сессии у задачи не было");
    let log = s.git(&["log", "--all", "--format=%s"]);
    assert!(log.lines().any(|line| line == "shop-1: Схема"), "{log}");
}

#[test]
fn an_agent_goes_on_in_the_copy_where_the_person_wrote() {
    let s = Stand::new("mine_given");
    let (run, at) = taken_by_the_person(&s);
    fs::write(at.join("shop-1.txt"), "всё моё\n").unwrap();

    assert!(s.run(&["mine", "shop-1", "--agent"]).status.success());

    s.until(&["status"], "показывает план");
    s.run(&["retry", "shop-1"]);
    let out = text(&run.wait_with_output().unwrap());
    assert!(out.contains("запущена") && out.contains("влить разрешаете вы"), "{out}");
    assert_eq!(fs::read_to_string(at.join("shop-1.txt")).unwrap(), "всё моё\nshop-1\n");
    assert!(!s.run(&["mine", "shop-1", "--agent"]).status.success(), "код писал уже агент");
}

#[test]
fn a_task_marked_as_mine_waits_for_the_person_until_it_is_given_back() {
    let s = Stand::new("mine_marked");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","mode:mine"]}]"#);
    let run = s.command(&["run", "--group", "rel"]).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["log"], "пишите код здесь");

    assert!(s.run(&["mine", "shop-1", "--agent"]).status.success());

    let out = text(&run.wait_with_output().unwrap());
    assert!(out.contains("запущена"), "{out}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("mode:mine"));
}

#[test]
fn deciding_alone_still_holds_a_migration_the_description_did_not_name() {
    let s = Stand::new("alone_migration");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("migrates", "");
    // Часы человека начнутся через два часа: сейчас его нет.
    let present = hours_from(2, 2);
    assert!(s.run(&["config", "set", "queue.present", &present]).status.success());
    let board = Board::open(&s.root.join("home/.config/bdvr"), &s.root.join("project")).unwrap();
    let target = Target::Group("rel".into());
    let plan = Plan { target, at: None, parallel: 1, accept: false, always: true, alone: true };
    board.set_plan(Some(&plan)).unwrap();

    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());

    let since = Instant::now();
    while board.queue().unwrap().is_none_or(|queue| queue.parked.is_empty()) {
        assert!(since.elapsed() < HANG, "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(200));
    }
    let queue = board.queue().unwrap().unwrap();
    assert!(queue.alone && queue.done.is_empty(), "{}", text(&s.run(&["log"])));
    assert!(s.run(&["stop"]).status.success());
}
