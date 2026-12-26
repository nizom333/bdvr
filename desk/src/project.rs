//! Готовность проекта к очереди: та же проверка, что `bdvr setup`, и что можно сделать с находкой.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use bdvr::flow::Flow;
use bdvr::setup::{self, Finding, Kind, Report};
use bdvr::{claude, config, tasks};

/// Стоит ли скилл очереди в проекте.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stands {
    Yes,
    /// Текст другой, чем вшитый в программу.
    Differs,
    No,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Project {
    pub report: Report,
    pub skills: Vec<(&'static str, Stands)>,
    /// Задачи в своём хранилище, а не в beads.
    pub own_tasks: bool,
    /// Основная ветка; `None` — проект не в git.
    pub base: Option<String>,
}

/// Чем программа отвечает на находку.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cure {
    /// Поставить скиллы, которых нет.
    Place,
    /// Заменить и те, текст которых в проекте другой.
    Replace,
    /// Перенести черновики сессии в `.claude`.
    Drafts,
    /// Положить короткую справку о задачах.
    Prime,
    /// Правка файлов проекта: это работа сессии.
    Session,
    /// Нужна команда человека: сессия настройки команд не запускает.
    Copy,
}

pub fn cure(found: &Finding) -> Cure {
    match found.kind {
        Kind::OldSkills if found.how == "bdvr setup --skills" => Cure::Place,
        Kind::OldSkills if found.how.ends_with("--force") => Cure::Replace,
        Kind::Drafts => Cure::Drafts,
        Kind::LongPrime => Cure::Prime,
        Kind::NoGate
        | Kind::NoFinal
        | Kind::NoMap
        | Kind::NoVerify
        | Kind::TooLong
        | Kind::LongLine
        | Kind::RuleForAll
        | Kind::TrackerManual
        | Kind::Shout
        | Kind::Litter
        | Kind::Skills => Cure::Session,
        _ => Cure::Copy,
    }
}

/// Папка аккаунта, из которого пойдёт сессия, и основной ли он.
fn account(home: &Path) -> (std::path::PathBuf, bool) {
    let other = claude::account_from_env(home);
    let main = other.is_none();
    (other.unwrap_or_else(|| home.join(".claude")), main)
}

/// Читает файлы и спрашивает git: не из главного потока.
pub fn read(home: &Path, project: &Path) -> Project {
    let kind = tasks::Door::of(home, project).map(|door| door.kind()).unwrap_or_default();
    tasks::speak(kind);
    let report = setup::report(home, project, &account(home).0);
    let skills = setup::SKILLS.iter().map(|(name, _)| {
        let file = project.join(setup::skill_file(name));
        let stands = match setup::read(&file) {
            Some(now) if setup::skill_differs(name, &now) => Stands::Differs,
            Some(_) => Stands::Yes,
            // Что-то на месте файла лежит, но прочитать это нельзя.
            None if file.exists() => Stands::Differs,
            None => Stands::No,
        };
        (*name, stands)
    });
    let layers = config::layers(home, project).0;
    let base = project.join(".git").exists().then(|| Flow::of(&layers).main().to_owned());
    Project { skills: skills.collect(), report, own_tasks: kind == tasks::Kind::Own, base }
}

static FIXING: AtomicBool = AtomicBool::new(false);

/// Идёт ли сессия, исправляющая находки: и начатая из прежнего окна.
pub fn fixing() -> bool {
    FIXING.load(Ordering::SeqCst)
}

/// Делает то, что может сама программа. `Cure::Copy` делать нечего.
pub fn apply(project: &Path, cure: Cure) -> Result<(), String> {
    let done = match cure {
        Cure::Place => setup::install(project, false).map(drop),
        Cure::Replace => setup::install(project, true).map(drop),
        Cure::Drafts => setup::accept(project).map(drop),
        Cure::Prime => setup::prime(project),
        Cure::Session | Cure::Copy => Ok(()),
    };
    done.map_err(|e| e.to_string())
}

/// Платная сессия по всем находкам, что ей по силам, а с `only` — по одной. Вернёт, что она ответила.
pub fn fix(home: &Path, project: &Path, only: Option<&str>) -> Result<String, String> {
    if FIXING.swap(true, Ordering::SeqCst) {
        return Err("сессия уже идёт".into());
    }
    let answer = run(home, project, only);
    FIXING.store(false, Ordering::SeqCst);
    answer
}

fn run(home: &Path, project: &Path, only: Option<&str>) -> Result<String, String> {
    let mut report = read(home, project).report;
    report.findings.retain(|f| cure(f) == Cure::Session && only.is_none_or(|what| f.what == what));
    if report.findings.is_empty() {
        return Err("сессии исправлять нечего".into());
    }
    let main = account(home).1;
    let out = setup::session(project, &report, setup::MODEL, setup::BUDGET, main).output();
    let out = out.map_err(|e| format!("не запустился claude: {e}"))?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(format!("сессия закончилась ошибкой: {}", if why.is_empty() { said } else { why }));
    }
    setup::tidy_after(project).map_err(|e| format!("короткая справка не записана: {e}"))?;
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_finding_of_an_empty_project_has_an_action_and_skills_are_placed_by_the_program() {
        let home = std::env::temp_dir().join(format!("bdvr-ready-{}", std::process::id()));
        let project = home.join("shop");
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&project).expect("папка");
        let of = |read: &Project, cured: Cure| read.report.findings.iter().any(|f| cure(f) == cured);

        let before = read(&home, &project);
        assert!(of(&before, Cure::Place) && of(&before, Cure::Session), "{:?}", before.report.findings);
        assert!(before.skills.iter().all(|(_, s)| *s == Stands::No));

        apply(&project, Cure::Place).expect("поставить");
        std::fs::write(project.join(setup::skill_file("bdvr")), "своё").expect("правка");
        let after = read(&home, &project);
        assert!(of(&after, Cure::Replace) && !of(&after, Cure::Place), "{:?}", after.report.findings);
        assert_eq!(after.skills[0], ("bdvr", Stands::Differs));
        assert_eq!(after.skills[1].1, Stands::Yes);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_in_place_of_a_skill_does_not_hang_the_screen() {
        let home = std::env::temp_dir().join(format!("bdvr-ready-pipe-{}", std::process::id()));
        let project = home.join("shop");
        let _ = std::fs::remove_dir_all(&home);
        let file = project.join(setup::skill_file("bdvr"));
        std::fs::create_dir_all(file.parent().expect("папка")).expect("папка скилла");
        assert!(std::process::Command::new("mkfifo").arg(&file).status().expect("mkfifo").success());
        let (said, heard) = std::sync::mpsc::channel();
        let at = project.clone();
        std::thread::spawn(move || said.send(read(&home, &at).skills[0]));
        let skill = heard.recv_timeout(std::time::Duration::from_secs(10)).expect("чтение не кончилось");
        assert_eq!(skill, ("bdvr", Stands::Differs));
        let _ = std::fs::remove_dir_all(project.parent().expect("дом"));
    }
}
