//! Своё окошко терминала: команда в псевдотерминале и её картинка. Внешний терминал о нём не знает: всё,
//! что команда пишет, разбирает `picture`, а наружу уходят только знаки и цвета: экрану — в буфер ratatui,
//! окну — строками.
//!
//! Сессию агента держит сам Claude Code, поэтому закрыть окошко с `claude attach` можно в любой миг.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::MouseEventKind;
use ratatui::layout::{Position, Rect};
use rustix::process::{Pid, Signal, kill_process, kill_process_group, test_kill_process};

use crate::proc::{self, Cmd};

pub mod picture;

/// Окно от ratatui не зависит, а клавиши называет так же.
pub use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};

use picture::{Line, Picture};

/// Сколько ждать, пока команда закончит сама: экран всё это время стоит.
const GRACE: Duration = Duration::from_secs(1);

const LOOK: Duration = Duration::from_millis(10);

/// По этим переменным программа узнаёт внешний терминал и просит то, чего окошко не умеет; размер из
/// `LINES` и `COLUMNS` перебил бы настоящий.
const OUTER: &[&str] = &[
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "ITERM_SESSION_ID",
    "KITTY_WINDOW_ID",
    "WEZTERM_PANE",
    "GHOSTTY_RESOURCES_DIR",
    "VTE_VERSION",
    "TMUX",
    "TMUX_PANE",
    "STY",
    "LINES",
    "COLUMNS",
];

pub struct Pane {
    picture: Arc<Mutex<Picture>>,
    fresh: Arc<AtomicBool>,
    /// Вывод дочитан до конца.
    drained: Arc<AtomicBool>,
    /// Пишет отдельный поток: команда, которая не читает ввод, остановила бы экран.
    input: Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    code: Option<u32>,
}

impl Pane {
    /// Запускает команду в терминале `rows` на `cols`. Срок `c.timeout` здесь не действует.
    pub fn open(c: &Cmd, rows: u16, cols: u16) -> Result<Self> {
        Self::show(c, Picture::new(rows, cols))
    }

    /// То же с готовой пустой картинкой: у неё своя длина истории.
    pub fn show(c: &Cmd, picture: Picture) -> Result<Self> {
        // Без папки библиотека молча запустила бы команду в домашней.
        ensure!(c.dir.is_dir(), "нет папки {}", c.dir.display());
        let pair = native_pty_system().openpty(size(&picture)).context("не открыть псевдотерминал")?;
        let output = pair.master.try_clone_reader()?;
        let keyboard = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(builder(c)).with_context(|| format!("не запускается {}", c.program))?;
        // Пока открыт свой конец, конца вывода не дождаться.
        drop(pair.slave);
        let (picture, fresh) = (Arc::new(Mutex::new(picture)), Arc::new(AtomicBool::new(true)));
        let (input, typed) = mpsc::channel();
        thread::spawn(move || type_in(keyboard, &typed));
        let (seen, news, answers) = (picture.clone(), fresh.clone(), input.clone());
        let drained = Arc::new(AtomicBool::new(false));
        let done = drained.clone();
        thread::spawn(move || {
            watch(output, &seen, &news, &answers);
            done.store(true, Ordering::SeqCst);
        });
        Ok(Self { picture, fresh, drained, input, master: pair.master, child, code: None })
    }

    /// Изменилась ли картинка с прошлого вопроса.
    pub fn fresh(&self) -> bool {
        self.fresh.swap(false, Ordering::SeqCst)
    }

    /// Рисует картинку в `area` и отдаёт место курсора, если он виден.
    pub fn draw(&self, area: Rect, buf: &mut Buffer) -> Option<Position> {
        self.look().draw(area, buf)
    }

    /// Читает картинку под замком: всё прочитанное — одного мига.
    pub fn read<T>(&self, read: impl FnOnce(&Picture) -> T) -> T {
        read(&self.look())
    }

    /// Новый размер; команда узнаёт о нём сама, сигналом от терминала.
    pub fn resize(&self, rows: u16, cols: u16) -> Result<()> {
        let mut picture = self.look();
        if picture.resize(rows, cols) {
            self.fresh.store(true, Ordering::SeqCst);
            self.master.resize(size(&picture))?;
        }
        Ok(())
    }

    pub fn key(&self, key: KeyEvent) {
        let bytes = self.look().key(key);
        self.send(bytes);
    }

    /// Мышь внешнего экрана; `area` — где на нём нарисовано окошко. Колесо без интереса команды листает историю.
    pub fn mouse(&self, event: MouseEvent, area: Rect) {
        let bytes = self.look().mouse(event, area);
        self.send(bytes);
    }

    /// Щелчок колеса над знаком в строке `row` и столбце `col`, от нуля.
    pub fn wheel(&self, up: bool, row: u16, col: u16) {
        let kind = if up { MouseEventKind::ScrollUp } else { MouseEventKind::ScrollDown };
        let mut picture = self.look();
        let (rows, cols) = picture.size();
        let event = MouseEvent { kind, column: col, row, modifiers: KeyModifiers::NONE };
        let bytes = picture.mouse(event, Rect::new(0, 0, cols, rows));
        drop(picture);
        self.send(bytes);
    }

    pub fn paste(&self, text: &str) {
        let bytes = self.look().paste(text);
        self.send(bytes);
    }

    /// Листает историю: `lines` больше нуля — к старому.
    pub fn scroll(&self, lines: isize) {
        self.look().scroll(lines);
        self.fresh.store(true, Ordering::SeqCst);
    }

    /// Код выхода команды, когда она закончилась.
    pub fn ended(&mut self) -> Option<u32> {
        if self.code.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            // Сразу, а не при закрытии: к тому времени её номер мог бы достаться чужой группе.
            if let Some(group) = self.pid() {
                let _ = kill_process_group(group, Signal::KILL);
            }
            self.code = Some(status.exit_code());
        }
        self.code
    }

    /// Последняя непустая строка закончившейся команды: по ней видно, почему она закончилась.
    pub fn last_line(&self) -> Option<String> {
        let until = Instant::now() + GRACE;
        while !self.drained.load(Ordering::SeqCst) && Instant::now() < until {
            thread::sleep(LOOK);
        }
        let lines = self.look().lines();
        let text = |line: &Line| line.iter().map(|run| run.text.as_str()).collect::<String>().trim().to_owned();
        lines.iter().rev().map(text).find(|l| !l.is_empty())
    }

    fn look(&self) -> MutexGuard<'_, Picture> {
        self.picture.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, bytes: Vec<u8>) {
        self.fresh.store(true, Ordering::SeqCst);
        if !bytes.is_empty() {
            // Команда закончилась — писать некому.
            let _ = self.input.send(bytes);
        }
    }

    fn pid(&self) -> Option<Pid> {
        Pid::from_raw(self.child.process_id()?.try_into().ok()?)
    }

    /// Все, чей терминал — это окошко: оболочка даёт фоновым командам свои группы. Ушедших в свой сеанс,
    /// как фоновая служба Claude Code, здесь нет.
    fn family(&self) -> Vec<Pid> {
        let Some(tty) = self.master.tty_name() else { return Vec::new() };
        let tty = tty.strip_prefix("/dev").unwrap_or(&tty).to_string_lossy().trim_start_matches('/').to_owned();
        let list = proc::run(&Cmd {
            program: "ps".into(),
            args: vec!["-o".into(), "pid=".into(), "-t".into(), tty],
            only: None,
            env: Vec::new(),
            dir: "/".into(),
            timeout: GRACE,
        });
        list.unwrap_or_default().lines().filter_map(|l| Pid::from_raw(l.trim().parse().ok()?)).collect()
    }
}

impl Drop for Pane {
    /// Команда должна закончиться раньше, чем закроется её ввод: закрываясь, библиотека пишет в него Enter и
    /// Ctrl+D, и живая сессия приняла бы их за нажатые человеком.
    fn drop(&mut self) {
        if self.ended().is_some() {
            return;
        }
        let Some(group) = self.pid() else { return };
        let family = self.family();
        // CONT — остановленной по Ctrl+Z: иначе она о HUP не узнает.
        for signal in [Signal::HUP, Signal::CONT] {
            let _ = kill_process_group(group, signal);
            for pid in &family {
                let _ = kill_process(*pid, signal);
            }
        }
        let until = Instant::now() + GRACE;
        let alive = |pid: &&Pid| test_kill_process(**pid).is_ok();
        while (self.ended().is_none() || family.iter().any(|p| alive(&p))) && Instant::now() < until {
            thread::sleep(LOOK);
        }
        if self.code.is_none() {
            let _ = kill_process_group(group, Signal::KILL);
        }
        for pid in family.iter().filter(alive) {
            let _ = kill_process(*pid, Signal::KILL);
        }
        let until = Instant::now() + GRACE;
        while self.ended().is_none() && Instant::now() < until {
            thread::sleep(LOOK);
        }
    }
}

fn size(picture: &Picture) -> PtySize {
    let (rows, cols) = picture.size();
    PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
}

/// Та же команда для библиотеки: окружение собирается заново, своё она подмешала бы целиком.
fn builder(c: &Cmd) -> CommandBuilder {
    let mut to = CommandBuilder::new(&c.program);
    to.args(&c.args);
    to.cwd(&c.dir);
    to.env_clear();
    if c.only.is_none() {
        for (name, value) in std::env::vars_os() {
            to.env(name, value);
        }
    }
    for (name, value) in c.command().get_envs() {
        match value {
            Some(value) => to.env(name, value),
            None => to.env_remove(name),
        }
    }
    for name in OUTER {
        to.env_remove(OsString::from(name));
    }
    to.env("TERM", "xterm-256color");
    to.env("COLORTERM", "truecolor");
    to
}

fn type_in(mut keyboard: Box<dyn Write + Send>, typed: &Receiver<Vec<u8>>) {
    while let Ok(bytes) = typed.recv() {
        if keyboard.write_all(&bytes).is_err() {
            break;
        }
    }
}

fn watch(mut output: Box<dyn Read + Send>, picture: &Mutex<Picture>, fresh: &AtomicBool, answers: &Sender<Vec<u8>>) {
    let mut buf = [0; 16 * 1024];
    while let Ok(n) = output.read(&mut buf) {
        if n == 0 {
            break;
        }
        let answer = picture.lock().unwrap_or_else(PoisonError::into_inner).feed(&buf[..n]);
        fresh.store(true, Ordering::SeqCst);
        if !answer.is_empty() {
            let _ = answers.send(answer);
        }
    }
}
