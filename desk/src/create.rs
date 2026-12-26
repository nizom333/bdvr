//! Поручения формы «Новая задача»: само дело делает `bdvr::compose`.

use std::fs;
use std::path::{Path, PathBuf};

use bdvr::board::Board;
use bdvr::claude::Claude;
use bdvr::clip;
use bdvr::compose::{self, Alike, Draft, Part, ProjectLog, Proposal};
use bdvr::forecast::Moment;
use bdvr::screen::Shot;
use bdvr::tasks::Door;
use bdvr::view;
use bdvr::watch::{self, Shared};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::act::{Refusal, Result};
use crate::fixes;

#[derive(Deserialize, Serialize)]
pub struct Epic {
    pub id: String,
    pub title: String,
}

#[derive(Deserialize, Serialize)]
pub struct Form {
    /// Последняя ошибка из журнала проекта, если журнал есть.
    pub log: Option<ProjectLog>,
    /// Незакрытые эпики.
    pub epics: Vec<Epic>,
}

#[derive(Deserialize, Serialize)]
pub struct Check {
    pub alike: Option<Alike>,
    /// Начнётся и будет готова; `None` — прогноза нет.
    pub soon: Option<(Moment, Moment)>,
}

/// Которую из трёх кнопок нажали.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// «Записать в очередь».
    Queue,
    /// «Просто записать».
    Aside,
    /// «Отложить».
    Later,
}

pub fn form(project: &Path, shot: &Shared) -> Form {
    let shot = watch::see(shot);
    let open = |shot: &Shot| {
        let issues = shot.forest.iter().flat_map(|f| f.issues());
        let epics = issues.filter(|i| i.issue_type == "epic" && !i.closed());
        epics.map(|i| Epic { id: i.id.clone(), title: watch::plain(&i.title) }).collect()
    };
    Form { log: compose::project_log(project), epics: open(&shot) }
}

pub fn check(shot: &Shared, draft: &Draft) -> Check {
    let shot = watch::see(shot);
    let now = Timestamp::now();
    let issues: Vec<_> = shot.forest.iter().flat_map(|f| f.issues().cloned()).collect();
    let titled = !draft.title.trim().is_empty();
    let alike = titled.then(|| compose::alike(&issues, &draft.title)).flatten();
    Check { alike, soon: view::soon(&shot, draft.issue("new", now), now) }
}

/// Задачу пишут и там, где очередь ещё не запускали: доска заводится при первой надобности.
fn board(home: &Path, project: &Path) -> Result<Board> {
    Ok(Board::open(&home.join(".config/bdvr"), project)?)
}

/// Модель спрашивают с того же аккаунта, что и очередь.
fn claude(home: &Path, project: &Path) -> Result<Claude> {
    Ok(watch::queue_claude(&board(home, project)?, home, project))
}

pub fn propose(home: &Path, project: &Path, draft: &Draft) -> Result<Proposal> {
    titled(draft)?;
    Ok(compose::propose(&claude(home, project)?, draft)?)
}

pub fn slice(home: &Path, project: &Path, draft: &Draft) -> Result<Vec<Part>> {
    titled(draft)?;
    Ok(compose::slice(&claude(home, project)?, &draft.title, &draft.details)?)
}

fn titled(draft: &Draft) -> Result<()> {
    if draft.title.trim().is_empty() { Err(Refusal::EmptyTitle) } else { Ok(()) }
}

/// Записывает задачу, а с частями — эпик из них. Отдаёт ID записанного.
pub fn write(home: &Path, project: &Path, draft: &Draft, parts: &[Part], keep: Keep) -> Result<String> {
    titled(draft)?;
    let door = Door::of(home, project)?;
    let later = matches!(keep, Keep::Later);
    if parts.is_empty() {
        return Ok(match keep {
            Keep::Aside => compose::write_aside(&door, &board(home, project)?, project, draft)?,
            _ => compose::write(&door, project, draft, later)?,
        });
    }
    if !matches!(keep, Keep::Aside) {
        return Ok(compose::write_parts(&door, draft, parts, later)?.0);
    }
    // Эпик стоит отложенным, пока очередь не узнает, что его задачи не брать.
    let board = board(home, project)?;
    let (epic, ids) = compose::write_parts(&door, draft, parts, true)?;
    for id in &ids {
        board.keep_out(id)?;
    }
    door.undefer(&epic)?;
    Ok(epic)
}

/// Похожая на `title` задача проекта; годится и там, где снимка проекта в окне нет.
pub fn alike(home: &Path, project: &Path, title: &str) -> Result<Option<Alike>> {
    Ok(compose::alike(&Door::of(home, project)?.list()?, title))
}

/// Записывает задачу из одного названия. Очередь задачу без критериев сразу отложила бы и позвала человека,
/// поэтому она стоит отложенной, пока [`settle`] не допишет их.
pub fn jot(home: &Path, project: &Path, draft: &Draft) -> Result<String> {
    write(home, project, draft, &[], Keep::Later)
}

/// Отдаёт записанную [`jot`] задачу очереди с предложенными критериями, а не вышло предложить — без них:
/// тогда о них спросит очередь.
pub fn settle(home: &Path, project: &Path, issue: &str, criteria: Result<Vec<String>>) -> Result<()> {
    let write = |criteria: Vec<String>| fixes::write(home, project, &board(home, project)?, issue, &criteria);
    let wrote = criteria.and_then(write);
    release(home, project, issue)?;
    wrote
}

/// Отдаёт задачу очереди как есть: дописывать её некому.
pub fn release(home: &Path, project: &Path, issue: &str) -> Result<()> {
    Ok(Door::of(home, project)?.undefer(issue)?)
}

/// Картинку из буфера кладёт файлом рядом с доской: `program` — `osascript`.
pub fn picture(home: &Path, project: &Path, program: &str) -> Result<PathBuf> {
    let png = clip::picture(program)?;
    let dir = board(home, project)?.dir().join("shots");
    let path = dir.join(format!("{}.png", Timestamp::now().as_millisecond()));
    fs::create_dir_all(&dir).and_then(|()| fs::write(&path, png)).map_err(anyhow::Error::from)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use bdvr::board::Demand;
    use bdvr::model::Status;
    use bdvr::store::Store;

    use super::*;

    fn stand(name: &str) -> (PathBuf, PathBuf) {
        let home = std::env::temp_dir().join(format!("bdvr-create-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let project = home.join("shop");
        // Настройка в самом проекте: файл человека увёл бы `XDG_CONFIG_HOME`, а без неё задачи ушли бы в beads.
        fs::create_dir_all(project.join(".bdvr")).expect("проект");
        fs::write(project.join(".bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status();
        assert!(git.expect("git").success());
        Store::create(&home.join(".config/bdvr"), &project, "shop", "t").expect("задачи");
        (home, project)
    }

    fn draft(title: &str) -> Draft {
        Draft { title: title.into(), criteria: vec!["Готово".into()], ..Draft::default() }
    }

    /// Что очередь не возьмёт. Соседний тест, запуская программу, на миг держит замок, и доска кажется
    /// ведомой: тогда вместо записи лежит поручение.
    fn kept(board: &Board) -> BTreeSet<String> {
        let mut all = board.dropped().expect("вне очереди");
        all.extend(board.demands().expect("поручения").into_iter().filter_map(|(_, d)| match d {
            Demand::Drop { issue } => Some(issue),
            _ => None,
        }));
        all
    }

    #[test]
    fn the_three_buttons_write_an_open_a_kept_out_and_a_deferred_task() {
        let (home, project) = stand("keep");
        let board = board(&home, &project).expect("доска");
        let ids = [Keep::Queue, Keep::Aside, Keep::Later]
            .map(|keep| write(&home, &project, &draft("Чек"), &[], keep).expect("записано"));

        let issues = Door::of(&home, &project).expect("задачи").list().expect("список");
        let status = |id: &str| issues.iter().find(|i| i.id == *id).expect("задача").status;
        assert_eq!([status(&ids[0]), status(&ids[1]), status(&ids[2])], [Status::Open, Status::Open, Status::Deferred]);
        assert_eq!(kept(&board).into_iter().collect::<Vec<_>>(), [ids[1].clone()]);
    }

    #[test]
    fn a_jotted_task_waits_for_its_criteria_and_then_opens_with_or_without_them() {
        let (home, project) = stand("jot");
        let only_title = |title: &str| Draft { title: title.into(), ..Draft::default() };
        let ids = ["Остаток", "Чек"].map(|t| jot(&home, &project, &only_title(t)).expect("записано"));
        let door = Door::of(&home, &project).expect("задачи");
        let task = |id: &str| door.list().expect("список").into_iter().find(|i| i.id == *id).expect("задача");
        assert_eq!(task(&ids[0]).status, Status::Deferred, "очередь ещё не берёт");
        let alike = alike(&home, &project, "остаток").expect("поиск").map(|a| a.id);
        assert_eq!(alike.as_ref(), Some(&ids[0]));

        settle(&home, &project, &ids[0], Ok(vec!["Остаток виден".into()])).expect("дописано");
        let done = task(&ids[0]);
        assert_eq!((done.status, done.acceptance_criteria.as_str()), (Status::Open, "- [ ] Остаток виден"));

        settle(&home, &project, &ids[1], Err(Refusal::EmptyTitle)).expect_err("причина не теряется");
        assert_eq!(task(&ids[1]).status, Status::Open, "без критериев спросит очередь");
    }

    #[test]
    fn a_big_work_kept_aside_keeps_every_part_out() {
        let (home, project) = stand("big");
        let part = |title: &str| Part {
            title: title.into(),
            what: String::new(),
            criteria: vec![],
            complexity: bdvr::rate::Level::Medium,
            risky: false,
            after: vec![],
        };
        let parts = [part("Таблица"), part("Экран")];
        let epic = write(&home, &project, &draft("Корзина"), &parts, Keep::Aside).expect("записано");

        let issues = Door::of(&home, &project).expect("задачи").list().expect("список");
        assert!(issues.iter().all(|i| i.status == Status::Open), "эпик снова открыт");
        let kept = kept(&board(&home, &project).expect("доска"));
        assert_eq!((kept.len(), kept.contains(&epic)), (2, false));
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_from_the_clipboard_becomes_a_file_beside_the_board() {
        use std::os::unix::fs::PermissionsExt;
        let (home, project) = stand("picture");
        let program = home.join("osascript");
        fs::write(&program, "#!/bin/sh\necho '«data PNGf89504E47»'\n").expect("подделка");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("права");
        let file = picture(&home, &project, program.to_str().expect("путь")).expect("файл");
        assert_eq!(fs::read(file).expect("картинка"), [0x89, 0x50, 0x4E, 0x47]);
    }
}
