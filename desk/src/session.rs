//! Терминал сессии внутри окна: `claude attach` в псевдотерминале (`bdvr::pane`), его картинка — странице, ввод
//! страницы — ему. Агента держит сам Claude Code: закрытый терминал его не останавливает.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bdvr::pane::picture::{Line, Picture};
use bdvr::pane::{KeyCode, KeyEvent, KeyModifiers, Pane};
use bdvr::proc::Cmd;
use bdvr::watch;
use serde::{Deserialize, Serialize};

use crate::act::{self, Refusal, Result};

/// Между кадрами: не чаще 30 раз в секунду.
const EVERY: Duration = Duration::from_millis(34);
/// Больше строк за кадр — это не спиннер и не набор, а перерисовка экрана.
const BULK: usize = 8;
/// Пауза после такого кадра. Замер страницы 26.12.2026: весь экран 30 раз в секунду стоил 17% ядра, 5 раз — 4%.
const REDRAW: Duration = Duration::from_millis(200);
/// Невидимое окно спрашивают реже: ответ даёт его главный поток.
const HIDDEN: Duration = Duration::from_millis(250);
/// Сколько верить ответу доски, ведёт ли очередь эту сессию: читать её на каждую клавишу незачем.
const LED: Duration = Duration::from_secs(2);

/// Сколько ждать, пока подключённая сессия станет принимать ввод.
const READY: Duration = Duration::from_secs(10);
/// Между включённой вставкой, текстом и Enter: иначе Enter попадает в саму вставку.
const SETTLE: Duration = Duration::from_millis(300);
/// Сколько ждать, пока вставленное появится в поле ввода.
const ECHO: Duration = Duration::from_secs(3);
/// Самый большой терминал и его история: знак занимает 32 байта, вместе это до 12 МБ из 20, на которые окну можно
/// вырасти.
const MOST: (u16, u16) = (200, 320);
const HISTORY: usize = 1000;

/// Что изменилось на терминале с прошлого кадра.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Frame {
    pub rows: u16,
    pub cols: u16,
    /// Изменившиеся строки с их номерами от нуля. Текст в них чужой: странице он только текст.
    pub lines: Vec<(u16, Line)>,
    /// Строка и столбец.
    pub cursor: Option<(u16, u16)>,
    /// Программа закончилась, кадров больше не будет.
    pub ended: Option<Ended>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ended {
    pub code: u32,
    /// Последняя строка: по ней видно почему.
    pub last: Option<String>,
}

/// Что страница передаёт терминалу.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Input {
    /// Клавиша, как её называет `KeyboardEvent.key`.
    Key {
        key: String,
        shift: bool,
        ctrl: bool,
        alt: bool,
        meta: bool,
    },
    Paste {
        text: String,
    },
    /// Щелчки колеса над знаком: больше нуля — к старому.
    Wheel {
        steps: i8,
        row: u16,
        col: u16,
    },
    Resize {
        rows: u16,
        cols: u16,
    },
}

/// Ведёт ли эту сессию очередь проекта: писать можно только в такую.
pub fn led(home: &Path, project: &Path, session: &str) -> Result<bool> {
    let Some(queue) = act::board(home, project)?.queue()? else { return Ok(false) };
    let jobs = queue.jobs.iter().map(|j| &j.session);
    Ok(jobs.chain(queue.parked.iter().map(|p| &p.session)).flatten().any(|s| s == session))
}

/// `claude attach` под аккаунтом, на котором идёт сессия.
pub fn command(home: &Path, project: &Path, session: &str) -> Result<Cmd> {
    if !led(home, project, session)? {
        return Err(foreign(session));
    }
    Ok(watch::queue_claude(&act::board(home, project)?, home, project).attached(session))
}

fn foreign(session: &str) -> Refusal {
    Refusal::ForeignSession { session: session.to_owned() }
}

/// Пишет строку работающей сессии: подключается к ней на время, вставляет и жмёт Enter. Enter — только когда
/// вставленное стоит в поле ввода: в открытом вопросе о разрешении он выбрал бы ответ за человека.
pub fn say(command: &Cmd, text: &str) -> Result<()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    deliver(&Mutex::new(Some(Pane::show(command, Picture::new(40, 120))?)), text)
}

/// Вставка и Enter по правилу [`say`] в уже открытый терминал. Замок берётся на каждый шаг отдельно: пока ждём
/// эха, терминал рисуется и принимает клавиши.
fn deliver(open: &Mutex<Option<Pane>>, text: &str) -> Result<()> {
    let until = Instant::now() + READY;
    loop {
        match lock(open).as_mut() {
            Some(pane) if pane.read(Picture::takes_paste) => break,
            Some(pane) => {
                if pane.ended().is_some() || Instant::now() > until {
                    return Err(Refusal::Unsent);
                }
            }
            None => return Err(Refusal::Unsent),
        }
        thread::sleep(EVERY);
    }
    thread::sleep(SETTLE);
    let first: String = text.lines().next().unwrap_or_default().chars().filter(|c| !c.is_whitespace()).collect();
    let start: String = first.chars().take(16).collect();
    // Короткую строку сравниваем целиком: с «1» начинается и пункт «1. Yes». Длинную вставку Claude Code заменяет
    // пометкой.
    let whole = start == first;
    let typed = |pane: &Pane| {
        let line = pane.read(prompt).unwrap_or_default();
        line.starts_with("[Pasted") || if whole { line == start } else { line.starts_with(&start) }
    };
    {
        let open = lock(open);
        let pane = open.as_ref().ok_or(Refusal::Unsent)?;
        // Уже стоит такая же строка — это история над открытым вопросом, а не пустое поле ввода.
        if typed(pane) {
            return Err(Refusal::Unsent);
        }
        pane.paste(text);
    }
    let until = Instant::now() + ECHO;
    loop {
        match lock(open).as_mut() {
            Some(pane) if typed(pane) => break,
            Some(pane) => {
                if pane.ended().is_some() || Instant::now() > until {
                    return Err(Refusal::Unsent);
                }
            }
            None => return Err(Refusal::Unsent),
        }
        thread::sleep(EVERY);
    }
    thread::sleep(SETTLE);
    {
        let open = lock(open);
        // За паузу мог открыться вопрос.
        let pane = open.as_ref().filter(|pane| typed(pane)).ok_or(Refusal::Unsent)?;
        pane.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    }
    thread::sleep(SETTLE);
    Ok(())
}

/// Последняя строка с приглашением, без него и без пробелов: поле ввода стоит ниже истории, а в открытом
/// вопросе это выбранный ответ.
fn prompt(picture: &Picture) -> Option<String> {
    picture.lines().iter().rev().find_map(|runs| {
        let line: String = runs.iter().map(|run| run.text.as_str()).collect();
        let typed = line.trim_start_matches(|c: char| c.is_whitespace() || c == '│').strip_prefix(['❯', '>'])?;
        Some(typed.chars().filter(|c| !c.is_whitespace() && *c != '│').collect())
    })
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

type Led = Box<dyn Fn() -> Result<bool> + Send>;

struct Terminal {
    window: String,
    session: String,
    /// `None` — закрыт.
    pane: Mutex<Option<Pane>>,
    /// Страница нарисовала прошлый кадр. Без этого у медленной или спящей страницы кадры копились бы в памяти.
    drawn: AtomicBool,
    /// Человек только что нажал клавишу или прокрутил: ответ ему паузы после перерисовки не ждёт.
    touched: AtomicBool,
    led: Mutex<(Led, Option<Instant>)>,
}

/// Что страница уже знает о терминале.
#[derive(Default)]
struct Seen {
    size: (u16, u16),
    lines: Vec<Line>,
    cursor: Option<(u16, u16)>,
    /// Картинка изменилась, а кадра ещё не было.
    news: bool,
}

enum Turn {
    Closed,
    Wait(Duration),
    Send(Frame),
}

impl Seen {
    /// Кадр из того, чего страница ещё не видела.
    fn frame(&mut self, pane: &Pane, ended: Option<Ended>) -> Option<Frame> {
        let (size, lines, cursor) = pane.read(|p| (p.size(), p.lines(), p.cursor()));
        // Другой размер — страница начинает с чистого листа.
        if size != self.size {
            self.lines.clear();
        }
        let same = size == self.size && cursor == self.cursor && ended.is_none();
        let new = |(row, line): &(usize, &Line)| self.lines.get(*row) != Some(*line);
        let changed: Vec<_> = lines.iter().enumerate().filter(new).map(|(row, l)| (row as u16, l.clone())).collect();
        let empty = changed.is_empty() && same;
        (self.size, self.lines, self.cursor) = (size, lines, cursor);
        (!empty).then_some(Frame { rows: size.0, cols: size.1, lines: changed, cursor, ended })
    }
}

impl Terminal {
    fn turn(&self, seen: &mut Seen, visible: &impl Fn() -> bool) -> Turn {
        {
            let mut pane = lock(&self.pane);
            let Some(pane) = pane.as_mut() else { return Turn::Closed };
            seen.news |= pane.fresh() || pane.ended().is_some();
        }
        if !seen.news || !self.drawn.load(Ordering::SeqCst) {
            return Turn::Wait(EVERY);
        }
        // Без замка: отвечает главный поток, а он может ждать этот же замок, закрывая терминал.
        if !visible() {
            return Turn::Wait(HIDDEN);
        }
        let mut pane = lock(&self.pane);
        let Some(pane) = pane.as_mut() else { return Turn::Closed };
        seen.news = false;
        let ended = pane.ended().map(|code| Ended { code, last: pane.last_line() });
        let Some(frame) = seen.frame(pane, ended) else { return Turn::Wait(EVERY) };
        self.drawn.store(false, Ordering::SeqCst);
        Turn::Send(frame)
    }

    /// Шлёт кадры, пока терминал открыт, программа идёт, а страница их принимает.
    fn follow(&self, visible: impl Fn() -> bool, send: impl Fn(Frame) -> bool) {
        let mut seen = Seen::default();
        loop {
            match self.turn(&mut seen, &visible) {
                Turn::Closed => return,
                Turn::Wait(pause) => thread::sleep(pause),
                Turn::Send(frame) => {
                    let last = frame.ended.is_some();
                    let bulk = frame.lines.len() > BULK;
                    if !send(frame) || last {
                        return;
                    }
                    let touched = self.touched.swap(false, Ordering::SeqCst);
                    thread::sleep(if bulk && !touched { REDRAW } else { EVERY });
                }
            }
        }
    }

    /// Очередь могла отпустить сессию, пока терминал открыт: смотреть её можно, писать — уже нет.
    fn writable(&self) -> Result<()> {
        let mut led = lock(&self.led);
        if led.1.is_some_and(|at| at.elapsed() < LED) {
            return Ok(());
        }
        led.1 = None;
        if !(led.0)()? {
            return Err(foreign(&self.session));
        }
        led.1 = Some(Instant::now());
        Ok(())
    }

    fn input(&self, input: Input) -> Result<()> {
        if matches!(input, Input::Key { .. } | Input::Paste { .. }) {
            self.writable()?;
        }
        let pane = lock(&self.pane);
        let Some(pane) = pane.as_ref() else { return Ok(()) };
        self.touched.store(true, Ordering::SeqCst);
        match input {
            Input::Key { key, shift, ctrl, alt, meta } => {
                if let Some(event) = pressed(&key, [shift, ctrl, alt, meta]) {
                    pane.key(event);
                }
            }
            Input::Paste { text } => pane.paste(&text),
            Input::Wheel { steps, row, col } => (0..steps.unsigned_abs()).for_each(|_| pane.wheel(steps > 0, row, col)),
            Input::Resize { rows, cols } => pane.resize(rows.min(MOST.0), cols.min(MOST.1))?,
        }
        Ok(())
    }

    /// Возвращается, когда программа закончилась.
    fn close(&self) {
        let pane = lock(&self.pane).take();
        drop(pane);
    }
}

/// Клавиша браузера; `None` — сама по себе она ничего не печатает.
fn pressed(key: &str, [shift, ctrl, alt, meta]: [bool; 4]) -> Option<KeyEvent> {
    let mut chars = key.chars();
    let code = match (chars.next()?, chars.next()) {
        (c, None) => KeyCode::Char(c),
        _ => match key {
            "Enter" => KeyCode::Enter,
            "Tab" => KeyCode::Tab,
            "Backspace" => KeyCode::Backspace,
            "Escape" => KeyCode::Esc,
            "ArrowUp" => KeyCode::Up,
            "ArrowDown" => KeyCode::Down,
            "ArrowLeft" => KeyCode::Left,
            "ArrowRight" => KeyCode::Right,
            "Home" => KeyCode::Home,
            "End" => KeyCode::End,
            "PageUp" => KeyCode::PageUp,
            "PageDown" => KeyCode::PageDown,
            "Insert" => KeyCode::Insert,
            "Delete" => KeyCode::Delete,
            _ => KeyCode::F(key.strip_prefix('F')?.parse().ok()?),
        },
    };
    // На Mac Option с буквой печатает другой знак, и браузер называет уже его.
    let alt = alt && !(cfg!(target_os = "macos") && !ctrl && matches!(code, KeyCode::Char(_)));
    let held = [
        (shift, KeyModifiers::SHIFT),
        (ctrl, KeyModifiers::CONTROL),
        (alt, KeyModifiers::ALT),
        (meta, KeyModifiers::SUPER),
    ];
    Some(KeyEvent::new(code, held.into_iter().filter(|(on, _)| *on).map(|(_, held)| held).collect()))
}

/// Открытые терминалы всех окон.
#[derive(Default)]
pub struct Terminals {
    last: AtomicU32,
    open: Mutex<HashMap<u32, Arc<Terminal>>>,
}

impl Terminals {
    /// Запускает `command` и шлёт её картинку в `send`, пока та отвечает `true`. `led` — можно ли в неё писать.
    pub fn open(
        &self,
        window: &str,
        command: &Cmd,
        (rows, cols): (u16, u16),
        led: impl Fn() -> Result<bool> + Send + 'static,
        visible: impl Fn() -> bool + Send + 'static,
        send: impl Fn(Frame) -> bool + Send + 'static,
    ) -> Result<u32> {
        let picture = Picture::keeping(rows.min(MOST.0), cols.min(MOST.1), HISTORY);
        let terminal = Arc::new(Terminal {
            window: window.to_owned(),
            session: command.args.last().cloned().unwrap_or_default(),
            pane: Mutex::new(Some(Pane::show(command, picture)?)),
            drawn: AtomicBool::new(true),
            touched: AtomicBool::new(false),
            led: Mutex::new((Box::new(led), None)),
        });
        let id = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        lock(&self.open).insert(id, Arc::clone(&terminal));
        thread::spawn(move || terminal.follow(visible, send));
        Ok(id)
    }

    fn of(&self, id: u32) -> Option<Arc<Terminal>> {
        lock(&self.open).get(&id).cloned()
    }

    /// Ввод в уже закрытый терминал пропадает: страница могла не успеть узнать.
    pub fn input(&self, id: u32, input: Input) -> Result<()> {
        self.of(id).map_or(Ok(()), |t| t.input(input))
    }

    /// Строка агенту в открытый терминал, с той же защитой, что у [`say`]. Ждёт эха — не с потока окна.
    pub fn say(&self, id: u32, text: &str) -> Result<()> {
        let terminal = self.of(id).ok_or(Refusal::Unsent)?;
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        terminal.writable()?;
        terminal.touched.store(true, Ordering::SeqCst);
        deliver(&terminal.pane, text)
    }

    pub fn drawn(&self, id: u32) {
        if let Some(terminal) = self.of(id) {
            terminal.drawn.store(true, Ordering::SeqCst);
        }
    }

    pub fn close(&self, id: u32) {
        let closed = lock(&self.open).remove(&id);
        if let Some(terminal) = closed {
            terminal.close();
        }
    }

    /// Закрывает все терминалы окна `window`.
    pub fn close_of(&self, window: &str) {
        self.close_where(|t| t.window == window);
    }

    pub fn close_all(&self) {
        self.close_where(|_| true);
    }

    fn close_where(&self, which: impl Fn(&Terminal) -> bool) {
        let closed: Vec<_> = lock(&self.open).extract_if(|_, t| which(t)).collect();
        closed.iter().for_each(|(_, terminal)| terminal.close());
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::mpsc::{self, Receiver};

    use bdvr::board::Board;
    use bdvr::engine::{Job, Queue, Words};
    use bdvr::forest::Target;
    use bdvr::proc::alive;
    use jiff::Timestamp;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bdvr-session-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        dir
    }

    fn sh(dir: &Path, script: &str) -> Cmd {
        Cmd {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            only: None,
            env: Vec::new(),
            dir: dir.to_owned(),
            timeout: Duration::ZERO,
        }
    }

    /// Терминал со скриптом вместо `claude attach` и страница, что рисует каждый кадр сразу.
    struct Stand {
        terminals: Arc<Terminals>,
        id: u32,
        frames: Receiver<Frame>,
        /// Строки, собранные из одних изменений.
        page: Vec<String>,
    }

    impl Stand {
        fn new(dir: &Path, script: &str, size: (u16, u16)) -> Self {
            Self::led(dir, script, size, || Ok(true))
        }

        fn led(dir: &Path, script: &str, size: (u16, u16), led: impl Fn() -> Result<bool> + Send + 'static) -> Self {
            let terminals = Arc::new(Terminals::default());
            let (to, frames) = mpsc::channel();
            let send = move |f| to.send(f).is_ok();
            let id = terminals.open("main", &sh(dir, script), size, led, || true, send).expect("терминал");
            Self { terminals, id, frames, page: Vec::new() }
        }

        fn next(&mut self) -> Frame {
            let frame = self.frames.recv_timeout(Duration::from_secs(30)).expect("кадр");
            self.terminals.drawn(self.id);
            self.page.resize(frame.rows.into(), String::new());
            for (row, line) in &frame.lines {
                self.page[usize::from(*row)] = line.iter().map(|run| run.text.as_str()).collect();
            }
            frame
        }

        fn wait(&mut self, part: &str) {
            let until = Instant::now() + Duration::from_secs(30);
            while !self.page.iter().any(|l| l.contains(part)) {
                assert!(Instant::now() < until, "нет {part:?}: {:?}", self.page);
                self.next();
            }
        }

        fn input(&self, input: Input) -> Result<()> {
            self.terminals.input(self.id, input)
        }

        fn key(&self, key: &str, held: [bool; 4]) -> Result<()> {
            let [shift, ctrl, alt, meta] = held;
            self.input(Input::Key { key: key.into(), shift, ctrl, alt, meta })
        }
    }

    fn paste(text: &str) -> Input {
        Input::Paste { text: text.into() }
    }

    #[test]
    fn only_changed_lines_are_sent_and_a_quiet_terminal_sends_nothing() {
        let script = "stty -echo; printf 'раз\\r\\nдва\\r\\nтри'; read x; printf '\\033[2;1Hdva'; read x";
        let mut stand = Stand::new(&folder("changed"), script, (5, 20));
        stand.wait("три");
        assert!(stand.frames.recv_timeout(Duration::from_millis(300)).is_err(), "изменений нет");

        stand.key("Enter", [false; 4]).expect("клавиша");
        stand.wait("dva");

        assert_eq!(stand.page[..3], ["раз", "dva", "три"]);
        stand.key("Enter", [false; 4]).expect("клавиша");
        let mut last = stand.next();
        while last.ended.is_none() {
            last = stand.next();
        }
        assert_eq!(last.ended, Some(Ended { code: 0, last: Some("три".into()) }));
        assert!(last.lines.is_empty(), "{last:?}");
    }

    fn megabytes() -> u64 {
        let out = Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().expect("ps");
        String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().expect("память") / 1024
    }

    #[test]
    fn an_endless_output_stays_within_twenty_megabytes() {
        let before = megabytes();
        // Самый широкий терминал, и все строки разные, в две краски: история заполняется целиком.
        let script = r#"exec awk 'BEGIN { while (1) { n++; printf "\033[31m%0159d\033[42m%0159d\033[0m\n", n, n } }'"#;
        let mut stand = Stand::new(&folder("flood"), script, (60, 9999));
        stand.wait("0001");
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(5) {
            assert_eq!(stand.next().cols, 320);
        }
        // История полна: дальше она не растёт, сколько бы программа ни печатала.
        let grown = megabytes().saturating_sub(before);
        assert!(grown <= 20, "память выросла на {grown} МБ");
    }

    #[test]
    fn a_screen_redrawn_over_and_over_is_sent_five_times_a_second() {
        let script = r#"exec awk 'BEGIN { while (1) print ++n }'"#;
        let mut stand = Stand::new(&folder("redraw"), script, (40, 80));
        stand.next();
        let since = Instant::now();
        let mut frames = 0;
        while since.elapsed() < Duration::from_secs(2) {
            stand.next();
            frames += 1;
        }
        assert!(frames <= 11, "{frames} кадров за две секунды");
    }

    #[test]
    fn a_fast_program_gets_at_most_thirty_frames_a_second() {
        // Маленький терминал: на большом кадры и без ограничения редкие.
        let script = r#"exec awk 'BEGIN { while (1) print ++n }'"#;
        let mut stand = Stand::new(&folder("rate"), script, (5, 20));
        stand.next();
        let since = Instant::now();
        let mut frames = 0;
        while since.elapsed() < Duration::from_secs(2) {
            stand.next();
            frames += 1;
        }
        assert!((2..=2 * 30).contains(&frames), "{frames} кадров");
    }

    #[test]
    fn nothing_is_sent_while_nobody_looks_and_the_picture_is_fresh_on_return() {
        let dir = folder("hidden");
        let terminals = Terminals::default();
        let (to, frames) = mpsc::channel();
        let looked = Arc::new(AtomicBool::new(false));
        let visible = Arc::clone(&looked);
        let script = "n=0; while :; do n=$((n+1)); echo $n; sleep 0.01; done";
        let visible = move || visible.load(Ordering::SeqCst);
        let send = move |f| to.send(f).is_ok();
        let id = terminals.open("main", &sh(&dir, script), (5, 20), || Ok(true), visible, send).expect("терминал");

        let quiet = Duration::from_millis(600);
        assert!(frames.recv_timeout(quiet).is_err(), "окно спрятано");
        looked.store(true, Ordering::SeqCst);
        let first = frames.recv_timeout(Duration::from_secs(5)).expect("кадр");
        assert!(!first.lines.is_empty());
        assert!(frames.recv_timeout(quiet).is_err(), "страница прошлый кадр ещё не нарисовала");
        terminals.drawn(id);
        assert!(frames.recv_timeout(Duration::from_secs(5)).is_ok());
        terminals.close(id);
    }

    #[test]
    fn keys_paste_size_and_wheel_reach_the_program() {
        let script = "stty raw -echo; printf '\\033[?2004h\\033[?1000h\\033[?1006hготов'
            head -c 33 | od -An -tx1; stty size; sleep 60";
        let mut stand = Stand::new(&folder("input"), script, (24, 80));
        stand.wait("готов");
        stand.input(Input::Resize { rows: 20, cols: 70 }).expect("размер");
        stand.key("ж", [false; 4]).expect("буква");
        stand.key("c", [false, true, false, false]).expect("ctrl");
        stand.key("Enter", [true, false, false, false]).expect("shift+enter");
        for (key, held) in
            [("Shift", [true, false, false, false]), ("Dead", [false; 4]), ("v", [false, false, false, true])]
        {
            stand.key(key, held).expect("ничего не печатает");
        }
        stand.input(paste("a\x1b[201~")).expect("вставка");
        stand.input(Input::Wheel { steps: 1, row: 1, col: 2 }).expect("колесо");
        stand.wait("20 70");
        let got = stand.page.join(" ").replace("готов", "").split_whitespace().collect::<Vec<_>>().join(" ");
        let pasted = "1b 5b 32 30 30 7e 61 5b 32 30 31 7e 1b 5b 32 30 31 7e";
        assert_eq!(got, format!("d0 b6 03 1b 0d {pasted} 1b 5b 3c 36 34 3b 33 3b 32 4d 20 70"));
    }

    #[test]
    fn closing_the_terminal_or_its_window_ends_the_program_and_spares_the_session() {
        // Агент живёт в своём сеансе, как у фоновой службы Claude Code.
        let script =
            "perl -e 'use POSIX; fork and exit; setsid; open F, \">agent\"; print F $$; close F; exec qw(sleep 60)'
            echo $$ > attach; echo готов; exec cat";
        let pid = |dir: &Path, name: &str| -> u32 {
            let read = || std::fs::read_to_string(dir.join(name)).ok()?.trim().parse().ok();
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                if let Some(pid) = read() {
                    return pid;
                }
                assert!(Instant::now() < until, "нет {name}");
                thread::sleep(Duration::from_millis(10));
            }
        };
        type Way = (&'static str, fn(&Stand));
        let ways: [Way; 3] = [
            ("terminal", |s| s.terminals.close(s.id)),
            ("window", |s| s.terminals.close_of("main")),
            ("exit", |s| s.terminals.close_all()),
        ];
        for (name, close) in ways {
            let dir = folder(name);
            let mut stand = Stand::new(&dir, script, (5, 40));
            stand.wait("готов");
            let (attach, agent) = (pid(&dir, "attach"), pid(&dir, "agent"));
            stand.terminals.close_of("другое окно");
            assert!(alive(attach) && alive(agent));

            close(&stand);

            assert!(!alive(attach), "{name}");
            assert!(alive(agent), "{name}");
            stand.key("a", [false; 4]).expect("ввод в закрытый пропадает");
            Command::new("kill").arg(agent.to_string()).status().expect("kill");
        }
    }

    #[test]
    fn only_a_session_of_the_project_queue_can_be_opened_and_written_to() {
        let home = folder("led");
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка");
        assert_eq!(command(&home, &project, "ab12").err(), Some(Refusal::NoBoard));
        let board = Board::open(&home.join(".config/bdvr"), &project).expect("доска");
        assert_eq!(command(&home, &project, "ab12").err(), Some(foreign("ab12")), "очереди нет");
        let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
        let since = Timestamp::UNIX_EPOCH;
        let session = Some("ab12".to_owned());
        queue.jobs.push(Job { issue: "a".into(), session, since, stopped: false, words: Words::GoOn });
        board.save(&queue).expect("очередь");

        let attach = command(&home, &project, "ab12").expect("своя");
        assert_eq!((attach.program.as_str(), attach.args), ("claude", vec!["attach".into(), "ab12".into()]));
        assert_eq!(command(&home, &project, "cd34").err(), Some(foreign("cd34")));

        // Очередь отпустила сессию, пока терминал открыт.
        let asked = move || led(&home, &project, "ab12");
        let mut stand = Stand::led(&folder("released"), "stty -echo; echo готов; cat", (5, 40), asked);
        stand.wait("готов");
        stand.input(paste("своё\r")).expect("ведёт");
        stand.wait("своё");
        queue.jobs.clear();
        board.save(&queue).expect("очередь");
        thread::sleep(LED);
        assert!(matches!(stand.input(paste("чужое\r")), Err(Refusal::ForeignSession { .. })));
        assert!(matches!(stand.key("a", [false; 4]), Err(Refusal::ForeignSession { .. })));
        assert!(stand.frames.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn a_line_written_to_the_agent_arrives_as_a_paste_and_enter() {
        let dir = folder("say");
        // Как настоящая сессия: сначала включает вставку, потом читает строку.
        let script = "stty -echoctl; sleep 0.3; printf '\\033[?2004h> '; IFS= read -r line; printf '%s' \"$line\" > said; sleep 5";
        say(&sh(&dir, script), "проверь и письмо без почты").expect("дошло");
        let said = std::fs::read_to_string(dir.join("said")).expect("строка");
        assert_eq!(said, "\x1b[200~проверь и письмо без почты\x1b[201~");
    }

    #[test]
    fn a_session_that_never_takes_input_is_said_not_to_have_got_the_line() {
        let dir = folder("unsaid");
        assert_eq!(say(&sh(&dir, "echo конец"), "привет"), Err(Refusal::Unsent));
    }

    #[test]
    fn enter_is_not_pressed_when_the_line_is_not_in_the_input_box() {
        // Как вопрос о разрешении: вставку поле не показывает, а Enter принял бы выбранный ответ.
        let asks = "Do you want to proceed?\\n❯ 1. Yes\\n  2. No\\n";
        // Тот же текст в истории над вопросом, и тот же текст, выведенный после вставки не в поле.
        for (name, screen, after) in [
            ("short", asks.to_owned(), ""),
            ("old", format!("❯ 1\\n{asks}"), ""),
            ("echo", asks.to_owned(), "1 passed"),
        ] {
            let dir = folder(name);
            let script = format!(
                "stty -echo -icanon min 1; printf '\\033[?2004h{screen}'; dd bs=1 count=1 >/dev/null 2>&1; \
                 printf '{after}'; IFS= read -r line; printf x > said"
            );
            assert_eq!(say(&sh(&dir, &script), "1"), Err(Refusal::Unsent), "{name}");
            assert!(!dir.join("said").exists(), "{name}: Enter нажат");
        }
    }
}
