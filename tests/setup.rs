//! Проверка проекта на папках, собранных в тесте.

use std::fs;
use std::path::Path;

use bdvr::setup::{self, Kind, Level, MAX_LINES};

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn kinds(r: &setup::Report) -> Vec<Kind> {
    r.findings.iter().map(|f| f.kind).collect()
}

#[test]
fn empty_project_is_not_ready() {
    let dir = tempfile::tempdir().unwrap();
    let r = setup::check(dir.path());
    assert!(!r.ready());
    assert_eq!(kinds(&r), [Kind::NoTasks, Kind::NoGate, Kind::NoMap]);
    assert!(setup::prompt(&r).contains("Stop: нет задач"));
}

#[test]
fn counts_everything_a_session_gets_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir_all(p.join(".beads")).unwrap();
    write(p, ".bdv/check", "#!/bin/sh\n");
    write(p, "CLAUDE.md", "@AGENTS.md\n\n# Проект\n\n```\n@not/a.file\n```\n");
    write(p, "AGENTS.md", "# Agents\n\nсм. @docs/more.md и @человек\n\n### Why bd?\n");
    write(p, "docs/more.md", "ещё\n");
    write(p, ".claude/rules/all.md", "всегда\n");
    write(p, ".claude/rules/php.md", "---\npaths:\n  - \"app/**\"\n---\nтолько для app\n");

    let r = setup::check(p);
    let loaded: Vec<&str> = r.loaded.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(loaded, ["CLAUDE.md", "AGENTS.md", "docs/more.md", ".claude/rules/all.md"]);
    assert_eq!(r.lines, 7 + 5 + 1 + 1);
    assert!(r.ready(), "{:?}", r.findings);
    assert_eq!(kinds(&r), [Kind::TrackerManual, Kind::RuleForAll, Kind::TooLong]);
    assert_eq!(r.findings[2].level, Level::Note, "до предела — к сведению");
}

#[test]
fn agents_md_alone_is_the_map() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "AGENTS.md", &"строка\n".repeat(MAX_LINES + 1));
    let r = setup::check(dir.path());
    assert_eq!(r.loaded[0].path, "AGENTS.md");
    let long = r.findings.iter().find(|f| f.kind == Kind::TooLong).unwrap();
    assert_eq!(long.level, Level::Fix);
    assert!(!kinds(&r).contains(&Kind::NoMap));
}

#[test]
fn long_lines_and_self_invoked_skills_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    write(p, "CLAUDE.md", &format!("коротко\n{}\n", "я".repeat(setup::LONG_LINE + 1)));
    write(p, ".claude/skills/auto/SKILL.md", "---\nname: auto\ndescription: сам\n---\nтело\n");
    write(p, ".claude/skills/hand/SKILL.md", "---\nname: hand\ndisable-model-invocation: true\n---\n");
    let r = setup::check(p);
    let line = r.findings.iter().find(|f| f.kind == Kind::LongLine).unwrap();
    assert!(line.what.starts_with("CLAUDE.md:2 "), "{}", line.what);
    let skills = r.findings.iter().find(|f| f.kind == Kind::Skills).unwrap();
    assert!(skills.what.contains("1 скиллов") && skills.what.ends_with(": auto"), "{}", skills.what);
}
