//! Окно bdvr. Данные берёт из библиотеки `bdvr`, рисует страница из `ui/`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod popout;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use bdvr::clip;
use bdvr::compose::{Draft, Part, Proposal};
use bdvr::forest::Target;
use bdvr::view::{self, View};
use bdvr::watch;
use bdvr_desk::act::{self, Refusal};
use bdvr_desk::projects::{self, Project};
use bdvr_desk::{create, diff, feed, fixes, session};
use jiff::Timestamp;
use tauri::ipc::Channel;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, RunEvent, State, WebviewWindow, WindowEvent};

/// Идущая слежка: новый жетон останавливает прежнюю.
#[derive(Default)]
struct Watch {
    alive: Arc<()>,
    wake: Option<Sender<feed::Wake>>,
    /// Что слежка прочитала о проекте: по этому форма новой задачи ищет похожую и берёт прогноз.
    shot: Option<watch::Shared>,
}

/// Слежка своя у каждого окна, по его имени; прочитанное о проекте у них общее ([`feed::Sources`]).
#[derive(Default)]
struct Watching(Mutex<HashMap<String, Watch>>);

impl Watching {
    fn shot(&self, window: &str) -> Result<watch::Shared, Refusal> {
        self.lock().get(window).and_then(|now| now.shot.clone()).ok_or(Refusal::NoBoard)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Watch>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self, window: &str, why: feed::Wake) {
        if let Some(wake) = self.lock().get(window).and_then(|w| w.wake.as_ref()) {
            // Поток кончился — будить некого.
            let _ = wake.send(why);
        }
    }

    /// Поручение меняет доску для всех окон.
    fn reread(&self) {
        let changed = Instant::now();
        for wake in self.lock().values().filter_map(|w| w.wake.as_ref()) {
            let _ = wake.send(feed::Wake::Reread(changed));
        }
    }

    fn forget(&self, window: &str) {
        self.lock().remove(window);
    }
}

fn home() -> Result<PathBuf, Refusal> {
    std::env::home_dir().ok_or(Refusal::NoHome)
}

fn other(e: impl std::fmt::Display) -> Refusal {
    Refusal::Other { text: format!("{e:#}") }
}

/// Файл с проектом, выбранным последним.
fn memory(app: &AppHandle) -> Result<PathBuf, Refusal> {
    Ok(app.path().app_config_dir().map_err(other)?.join("project"))
}

/// Не в главном потоке: пока Mac ждёт ответа о доступе к папке, чтение стоит, а окно рисуется.
#[tauri::command(async)]
fn projects(app: AppHandle) -> Result<Vec<Project>, Refusal> {
    let chosen = std::fs::read_to_string(memory(&app)?).map(PathBuf::from).ok();
    projects::list(&home()?, chosen.as_deref()).map_err(other)
}

fn on_screen(window: &WebviewWindow) -> bool {
    window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
}

/// Первое чтение папки проекта: на нём Mac спрашивает доступ и ждёт ответа.
fn readable(project: &Path) -> Result<(), Refusal> {
    match std::fs::read_dir(project) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Err(Refusal::Denied),
        // Остальное назовут те, кто читает дальше.
        _ => Ok(()),
    }
}

/// Начинает слать странице снимки проекта `path` и запоминает выбор. Не в главном потоке, как [`projects`].
#[tauri::command(async)]
fn watch(
    app: AppHandle,
    window: WebviewWindow,
    watching: State<'_, Watching>,
    sources: State<'_, feed::Sources>,
    path: PathBuf,
    channel: Channel<View>,
) -> Result<(), Refusal> {
    let alive = Arc::new(());
    let label = window.label().to_owned();
    watching.lock().insert(label.clone(), Watch { alive: Arc::clone(&alive), wake: None, shot: None });
    let memory = memory(&app)?;
    let kept = memory.parent().map_or(Ok(()), std::fs::create_dir_all);
    if let Err(e) = kept.and_then(|()| std::fs::write(&memory, path.display().to_string())) {
        eprintln!("выбор проекта не запомнен: {e}");
    }
    readable(&path)?;
    let visible = move || on_screen(&window);
    let send = move |view| {
        if let Err(e) = channel.send(view) {
            eprintln!("снимок не ушёл на страницу: {e}");
        }
    };
    let (wake, shot) = feed::follow(&sources, &home()?, &path, &alive, visible, send).map_err(other)?;
    let mut all = watching.lock();
    // Пока начинали, могли выбрать другой проект.
    if let Some(now) = all.get_mut(&label).filter(|now| Arc::ptr_eq(&now.alive, &alive)) {
        now.wake = Some(wake);
        now.shot = Some(shot);
    }
    Ok(())
}

/// Следующие снимки — с карточкой задачи `id`.
#[tauri::command]
fn look(window: WebviewWindow, watching: State<'_, Watching>, id: String) {
    watching.wake(window.label(), feed::Wake::Look(id));
}

#[tauri::command]
fn act(watching: State<'_, Watching>, path: PathBuf, what: act::Act) -> Result<(), Refusal> {
    act::perform(&home()?, &path, what)?;
    watching.reread();
    Ok(())
}

/// «Больше не останавливать здесь».
#[tauri::command(async)]
fn drop_stop(project: PathBuf, issue: String) -> Result<act::Dropped, Refusal> {
    act::never_here(&home()?, &project, &issue)
}

#[tauri::command(async)]
fn diff_review(project: PathBuf, issue: String) -> Result<diff::Review, Refusal> {
    diff::review(&home()?, &project, &issue)
}

#[tauri::command(async)]
fn diff_lines(project: PathBuf, issue: String, path: String) -> Result<diff::Lines, Refusal> {
    diff::lines(&home()?, &project, &issue, &path)
}

/// «Открыть в редакторе».
#[tauri::command(async)]
fn open_file(project: PathBuf, issue: String, path: String, line: u32) -> Result<(), Refusal> {
    diff::open_file(&home()?, &project, &issue, &path, line)
}

/// Экран «Начать»: считается, только пока он открыт.
#[tauri::command(async)]
fn start(
    window: WebviewWindow,
    watching: State<'_, Watching>,
    path: PathBuf,
    target: Target,
    at: Option<Timestamp>,
) -> Result<view::Start, Refusal> {
    let shot = watching.shot(window.label())?;
    let start = view::start(&mut watch::see(&shot), &target, at, Timestamp::now());
    start.map(|s| s.at(&path)).ok_or(Refusal::NoBoard)
}

/// Что форма новой задачи знает до того, как в ней набрали хоть слово.
/// Отдельно от снимка: читает задачи и git, поэтому зовётся, только когда страница просит.
#[tauri::command(async)]
fn fixes(path: PathBuf) -> Result<Vec<bdvr::check::Fix>, Refusal> {
    let mut found = fixes::check(&home()?, &path)?;
    // «Нужна ли ещё» показывает только новое окно: здешняя страница приняла бы это за критерии.
    found.retain(|fix| !matches!(fix, bdvr::check::Fix::Stale { .. }));
    Ok(found)
}

#[tauri::command(async)]
fn fixes_propose(path: PathBuf, issue: String) -> Result<Vec<String>, Refusal> {
    fixes::propose(&home()?, &path, &issue)
}

#[tauri::command(async)]
fn new_form(window: WebviewWindow, watching: State<'_, Watching>, path: PathBuf) -> Result<create::Form, Refusal> {
    Ok(create::form(&path, &watching.shot(window.label())?))
}

/// Похожая задача и время по прогнозу для набранного.
#[tauri::command(async)]
fn new_check(window: WebviewWindow, watching: State<'_, Watching>, draft: Draft) -> Result<create::Check, Refusal> {
    Ok(create::check(&watching.shot(window.label())?, &draft))
}

#[tauri::command(async)]
fn new_propose(path: PathBuf, draft: Draft) -> Result<Proposal, Refusal> {
    create::propose(&home()?, &path, &draft)
}

#[tauri::command(async)]
fn new_slice(path: PathBuf, draft: Draft) -> Result<Vec<Part>, Refusal> {
    create::slice(&home()?, &path, &draft)
}

#[tauri::command(async)]
fn new_write(
    watching: State<'_, Watching>,
    path: PathBuf,
    draft: Draft,
    parts: Vec<Part>,
    keep: create::Keep,
) -> Result<String, Refusal> {
    let id = create::write(&home()?, &path, &draft, &parts, keep)?;
    watching.reread();
    Ok(id)
}

/// Снимок из буфера обмена — файлом, который можно приложить.
#[tauri::command(async)]
fn new_picture(path: PathBuf) -> Result<PathBuf, Refusal> {
    create::picture(&home()?, &path, "osascript")
}

/// Терминала у окна нет: не взял `pbcopy` — это отказ, а не строка OSC 52.
struct NoTerminal;

impl Write for NoTerminal {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// «Написать агенту»: строка работающей сессии. Не в главном потоке: подключение длится секунды.
#[tauri::command(async)]
fn say(path: PathBuf, session: String, text: String) -> Result<(), Refusal> {
    session::say(&session::command(&home()?, &path, &session)?, &text)
}

#[tauri::command]
fn copy(path: PathBuf, session: Option<String>) -> Result<(), Refusal> {
    let line = act::command(&home()?, &path, session.as_deref())?;
    clip::copy(Command::new("pbcopy"), &line, &mut NoTerminal).map_err(|_| Refusal::NoClipboard)
}

/// Открывает сессию терминалом внутри окна и отдаёт его номер. Как и остальные команды терминала — не в главном
/// потоке: запуск и закрытие `claude` остановили бы окно.
#[tauri::command(async)]
fn terminal_open(
    window: WebviewWindow,
    terminals: State<'_, session::Terminals>,
    path: PathBuf,
    session: String,
    rows: u16,
    cols: u16,
    channel: Channel<session::Frame>,
) -> Result<u32, Refusal> {
    let home = home()?;
    let command = session::command(&home, &path, &session)?;
    let led = move || session::led(&home, &path, &session);
    let label = window.label().to_owned();
    let send = move |frame| channel.send(frame).is_ok();
    terminals.open(&label, &command, (rows, cols), led, move || on_screen(&window), send)
}

#[tauri::command(async)]
fn terminal_input(terminals: State<'_, session::Terminals>, id: u32, input: session::Input) -> Result<(), Refusal> {
    terminals.input(id, input)
}

/// Страница нарисовала последний кадр: можно слать следующий.
#[tauri::command(async)]
fn terminal_drawn(terminals: State<'_, session::Terminals>, id: u32) {
    terminals.drawn(id);
}

#[tauri::command(async)]
fn terminal_close(terminals: State<'_, session::Terminals>, id: u32) {
    terminals.close(id);
}

fn main() {
    let app = tauri::Builder::default()
        .manage(Watching::default())
        .manage(feed::Sources::default())
        .manage(session::Terminals::default())
        .invoke_handler(tauri::generate_handler![
            projects,
            watch,
            look,
            act,
            start,
            copy,
            say,
            fixes,
            fixes_propose,
            new_form,
            new_check,
            new_propose,
            new_slice,
            new_write,
            new_picture,
            terminal_open,
            terminal_input,
            terminal_drawn,
            terminal_close,
            drop_stop,
            diff_review,
            diff_lines,
            open_file,
            popout::popout,
            popout::popin
        ])
        // Перезагруженная страница о своих терминалах уже не знает.
        .on_page_load(|webview, page| {
            if page.event() == PageLoadEvent::Started {
                webview.state::<session::Terminals>().close_of(webview.label());
            }
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::Destroyed) {
                window.state::<session::Terminals>().close_of(window.label());
                window.state::<Watching>().forget(window.label());
            }
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            // По ⌘Q окна закрываются без своего события.
            if matches!(event, RunEvent::Exit) {
                app.state::<session::Terminals>().close_all();
            }
        }),
        Err(e) => {
            eprintln!("окно не открылось: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Страница двуязычна: текст отсюда человек с английской системой увидел бы по-русски.
    #[test]
    fn the_program_writes_no_texts_for_a_person() {
        let sources = [
            include_str!("main.rs"),
            include_str!("../../desk/src/act.rs"),
            include_str!("../../desk/src/create.rs"),
            include_str!("../../desk/src/diff.rs"),
            include_str!("../../desk/src/feed.rs"),
            include_str!("../../desk/src/fixes.rs"),
            include_str!("../../desk/src/lib.rs"),
            include_str!("../../desk/src/projects.rs"),
            include_str!("popout.rs"),
            include_str!("../../desk/src/session.rs"),
        ];
        let russian = |line: &str| {
            let code = line.split("//").next().unwrap_or_default();
            // Вывод в stderr окно не показывает.
            !code.contains("eprintln!")
                && code.split('"').skip(1).step_by(2).any(|s| s.chars().any(|c| ('а'..='я').contains(&c)))
        };
        let found: Vec<_> = sources
            .iter()
            .flat_map(|s| s.lines().take_while(|line| *line != "#[cfg(test)]"))
            .filter(|line| russian(line))
            .collect();
        assert!(found.is_empty(), "перенесите текст в window/ui/words.ts, а отсюда верните Refusal: {found:#?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_the_system_does_not_open_is_named_as_denied() {
        use std::os::unix::fs::PermissionsExt;

        let folder = std::env::temp_dir().join(format!("bdvr-window-denied-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("папка");
        let mode = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("права");
        assert!(readable(&folder).is_ok());
        mode(0o000);
        let got = readable(&folder);
        mode(0o700);
        std::fs::remove_dir(&folder).expect("уборка");
        assert!(matches!(got, Err(Refusal::Denied)));
        assert!(readable(&folder).is_ok(), "пропавшая папка — не отказ");
    }
}
