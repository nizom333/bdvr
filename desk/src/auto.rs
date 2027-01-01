//! Комната «Автоматика»: что сейчас выбрано в «Когда звать» и запись этого выбора.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use bdvr::board::{Board, Demand};
use bdvr::config;
use bdvr::flow::{Flow, Land};
use bdvr::how::{self, How, Uncalled};
use bdvr::kinds::{Answer, Kind, Rules};
use bdvr::settings::{self, Layer, Origin};
use bdvr::whatif::{self, History};
use bdvr::work;
use bdvr::{arch, tidy};

use crate::act;
use crate::settings::No;

/// Что показывает экран.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// Выбор этого проекта с доски; `None` — как в файле человека. Его и возвращает отмена.
    pub picked: Option<Rules>,
    /// То, что меняют нажатиями: остановки самого человека, без файла проекта.
    pub chosen: Rules,
    /// То, что действует: поверх — остановки файла проекта.
    pub rules: Rules,
    /// Добавленное файлом проекта: этого с экрана не снять.
    pub project: Rules,
    /// «Звать меня»: очередь принимает сама.
    pub accept: bool,
    pub always: bool,
    /// Ветка, куда приходит готовое.
    pub base: String,
    /// Ветка выпусков; без неё выпусков в пути нет.
    pub release: Option<String>,
    /// Перед основной веткой ждут человека (`git.land`).
    pub hold: bool,
    /// Прошлое для «что было бы»; `None` — очереди в проекте ещё не было.
    pub history: Option<Arc<History>>,
    /// Файлы настроек проекта и человека: пределы «Что чинит сама».
    pub layers: Vec<Layer>,
    /// Через сколько эпиков уборка и напоминание об архитектуре (доска); 0 — никогда.
    pub every: [u32; 2],
}

pub(crate) fn words(why: anyhow::Error) -> String {
    format!("{why:#}")
}

/// Доска, если она уже есть: чтение экрана её не заводит.
pub(crate) fn existing(home: &Path, project: &Path) -> Option<Board> {
    act::board(home, &work::main_folder(project)).ok()
}

pub(crate) fn made(home: &Path, project: &Path) -> Result<Board> {
    Board::open(&home.join(".config/bdvr"), &work::main_folder(project))
}

/// Идёт ли очередь проекта; доску не заводит.
pub fn running(home: &Path, project: &Path) -> bool {
    existing(home, project).is_some_and(|board| board.running())
}

/// Остановки проекта: из файла и те, с которыми начата очередь.
fn of_project(how: Option<&How>, files: &[Layer]) -> Rules {
    let written = settings::rules_of(files, Origin::Project);
    how.map_or(written.clone(), |how| how.project_rules.strictest(&written))
}

pub fn seen(home: &Path, project: &Path) -> Result<Seen, String> {
    read(home, project).map_err(words)
}

fn read(home: &Path, project: &Path) -> Result<Seen> {
    let files = config::applied(home, project).0;
    let board = existing(home, project);
    let note = |key| board.as_ref().map_or(Ok(None), |b: &Board| b.note::<Option<bool>>(key));
    let how = board.as_ref().map_or(Ok(None), |b| b.note::<How>(how::KEY))?;
    let picked = board.as_ref().map_or(Ok(None), |b| b.note::<Option<Rules>>(how::RULES))?.flatten();
    let chosen = picked.clone().unwrap_or_else(|| settings::rules_of(&files, Origin::Person));
    let theirs = of_project(how.as_ref(), &files);
    let rules = settings::rules_over(&files, Some(&chosen), &theirs).0;
    let always = note(how::ALWAYS)?.flatten().unwrap_or(false);
    let usual = || settings::find("queue.accept_changes").is_ok_and(|e| settings::resolve(e, &files).0.on());
    let accept = !always && note(how::CALL)?.flatten().unwrap_or_else(usual);
    let accept = accept && how::uncalled(how.as_ref(), &files, true) != Some(Uncalled::Project);
    let flow = Flow::of(&files);
    let history = match &board {
        // Не прочитались задачи — прогноза нет: пустой сказал бы «не позвала бы ни разу».
        Some(board) => act::tasks(home, project, board)
            .ok()
            .and_then(|tasks| tasks.list().ok())
            .and_then(|all| whatif::history(board, &all).ok())
            .map(Arc::new),
        None => None,
    };
    let every = match &board {
        Some(board) => [tidy::scheduled(board)?, arch::scheduled(board)?],
        None => [0, 0],
    };
    Ok(Seen {
        picked,
        chosen,
        rules,
        project: theirs,
        accept,
        always,
        base: flow.main().to_owned(),
        hold: flow.land != Land::Auto,
        release: flow.release,
        history,
        layers: files,
        every,
    })
}

/// Защита вида «Тронуты проверки» стала слабее: сняли остановку или агент решит за человека раньше.
fn loosens(was: &Rules, new: &Rules) -> bool {
    let of = |rules: &Rules| rules.get(Kind::Checks).unwrap_or_default();
    let wait = |rules: &Rules| of(rules).answer.unwrap_or(Answer::Wait);
    of(was).beyond(of(new)).stops() || wait(new) < wait(was)
}

/// Записывает выбор по видам, идущей очереди передаёт. Отдаёт словами то, что проект снять не дал.
/// `sure` — человек уже согласился ослабить проверки.
pub fn choose(home: &Path, project: &Path, chosen: Option<Rules>, sure: bool) -> Result<Vec<String>, No> {
    let refused = |why: anyhow::Error| No::Refused(words(why));
    let files = config::applied(home, project).0;
    let was = read(home, project).map_err(refused)?;
    let (next, kept) = settings::rules_over(&files, chosen.as_ref(), &was.project);
    if !sure && loosens(&was.rules, &next) {
        return Err(No::Weakens);
    }
    let write = || -> Result<()> {
        let board = made(home, project)?;
        how::call_rules(&board, &files, chosen)?;
        if board.running()
            && let Some(how) = board.note::<How>(how::KEY)?
        {
            how::send_rules(&board, &how)?;
        }
        Ok(())
    };
    write().map_err(refused)?;
    Ok(kept)
}

/// «Звать меня». Внутри — почему «не звать» выбрать нельзя.
pub fn call(home: &Path, project: &Path, accept: bool, always: bool) -> Result<Option<Uncalled>, String> {
    let write = || -> Result<Option<Uncalled>> {
        let board = made(home, project)?;
        let no = how::call(&board, &config::applied(home, project).0, accept, always)?;
        if no.is_none() && board.running() {
            board.demand(&Demand::Call { accept: accept && !always, always })?;
        }
        Ok(no)
    };
    write().map_err(words)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use bdvr::kinds::Rule;

    use super::*;

    fn stand(name: &str, project_file: &str) -> (PathBuf, PathBuf) {
        let home = std::env::temp_dir().join(format!("bdvr-auto-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let project = home.join("shop");
        fs::create_dir_all(project.join(".bdvr")).expect("папка проекта");
        fs::write(project.join(".bdvr/config.json"), project_file).expect("файл проекта");
        (home, project)
    }

    fn with(kind: Kind, text: &str) -> Rules {
        let mut rules = Rules::default();
        rules.set(kind, Rule::parse(text).expect("остановки"));
        rules
    }

    fn stops(seen: &Seen, kind: Kind) -> String {
        seen.rules.get(kind).unwrap_or_default().text()
    }

    #[test]
    fn a_stop_is_written_to_the_board_and_taken_back() {
        // Своё хранилище: прогноз читает задачи, а `bd` из окружения тесту не нужен.
        let (home, project) = stand("stop", r#"{"tasks": {"store": "own"}}"#);
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status();
        assert!(git.expect("git").success());
        bdvr::store::Store::create(&home.join(".config/bdvr"), &project, "shop", "тест").expect("хранилище");
        let was = seen(&home, &project).expect("прочитано");
        assert_eq!((was.picked.clone(), stops(&was, Kind::Hard), was.base.as_str()), (None, "none".into(), "develop"));
        assert!(existing(&home, &project).is_none(), "чтение не заводит доску");

        assert_eq!(choose(&home, &project, Some(with(Kind::Hard, "code")), false), Ok(Vec::new()));
        let now = seen(&home, &project).expect("прочитано");
        assert_eq!(stops(&now, Kind::Hard), "code");
        assert!(now.history.is_some());

        choose(&home, &project, was.picked, false).expect("отмена");
        assert_eq!(stops(&seen(&home, &project).expect("прочитано"), Kind::Hard), "none");
    }

    #[test]
    fn a_stop_of_the_project_stays_and_is_said_so() {
        let (home, project) = stand("theirs", r#"{"stops": {"money": "merge"}}"#);
        let kept = choose(&home, &project, Some(with(Kind::Money, "none")), true).expect("записано");
        assert_eq!(kept, Vec::<String>::new(), "человек своей остановки не ставил");
        assert_eq!(stops(&seen(&home, &project).expect("прочитано"), Kind::Money), "merge");
    }

    #[test]
    fn the_checks_row_gets_weaker_only_after_a_yes() {
        let (home, project) = stand("checks", "{}");
        choose(&home, &project, Some(with(Kind::Checks, "merge")), false).expect("строже — без вопроса");
        let none = Some(with(Kind::Checks, "none"));
        assert_eq!(choose(&home, &project, none.clone(), false), Err(No::Weakens));
        assert_eq!(stops(&seen(&home, &project).expect("прочитано"), Kind::Checks), "merge");

        let mut hurried = with(Kind::Checks, "merge");
        hurried.set(Kind::Checks, Rule { merge: true, answer: Some(Answer::After(30)), ..Rule::default() });
        assert_eq!(choose(&home, &project, Some(hurried), false), Err(No::Weakens));

        choose(&home, &project, none, true).expect("согласились");
        assert_eq!(stops(&seen(&home, &project).expect("прочитано"), Kind::Checks), "none");
    }

    #[test]
    fn the_level_is_remembered_and_the_project_may_forbid_silence() {
        let (home, project) = stand("call", r#"{"queue": {"accept_changes": false}}"#);
        assert_eq!(call(&home, &project, true, false), Ok(Some(Uncalled::Project)));
        assert_eq!(call(&home, &project, false, true), Ok(None));
        let now = seen(&home, &project).expect("прочитано");
        assert_eq!((now.accept, now.always), (false, true));
    }
}
