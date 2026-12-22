//! Серверы Dolt: остановленный сервер основной базы узнаётся по отказу `bd`, а лишние серверы
//! копий останавливаются.
//!
//! `bd` без `BEADS_DIR` поднимает в рабочей копии свой сервер Dolt, и тот переживает её:
//! 23.12.2026 на компьютере было 36 таких серверов, 818 МБ. Перед удалением копии он
//! останавливается.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::proc::alive;
use crate::words;

/// Чем поднять остановленный сервер. Данных команда не меняет.
pub const RAISE: &str = "bd --readonly dolt start";

/// Отказ `bd` из-за остановленного сервера; внутри — строка, по которой это видно. После серии
/// сбоев предохранитель `bd` сам сервер уже не поднимает.
#[derive(Debug)]
pub struct Down(pub String);

impl fmt::Display for Down {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&words::dolt_down(&self.0))
    }
}

impl std::error::Error for Down {}

/// Строка вывода `bd`, говорящая, что сервер не отвечает. Признаки — из старого bdv
/// (`internal/doltdiag`).
pub fn down(said: &str) -> Option<&str> {
    const SIGNS: [&str; 3] = ["circuit breaker is open", "server appears down", "connection refused"];
    said.lines().map(str::trim).find(|line| SIGNS.iter().any(|sign| line.contains(sign)))
}

/// Сколько ждать после TERM. Силой не убиваем: сервер пишет на диск.
const GRACE: Duration = Duration::from_secs(5);

/// Останавливает сервер копии `copy`, если он есть. Не вышло — одна строка в `say`: уборке это
/// не мешает.
///
/// Номер процесса берётся из файла копии, а доверия ему нет: трогаем только `dolt sql-server`
/// с рабочей папкой внутри копии. Сервер основной базы и чужие под это не подходят.
pub fn stop(copy: &Path, project: &Path, say: &dyn Fn(&str)) {
    let Ok(text) = fs::read_to_string(copy.join(".beads/dolt-server.pid")) else { return };
    let Ok(pid) = text.trim().parse::<u32>() else { return };
    let (Ok(root), Ok(project)) = (copy.canonicalize(), project.canonicalize()) else { return };
    // «Копия», внутри которой сам проект, — не копия.
    if project.starts_with(&root) || !is_server(pid) {
        return;
    }
    match cwd(pid) {
        Some(at) if at.starts_with(&root) => {}
        Some(_) => return,
        // Успел выйти сам — говорить не о чем.
        None if !alive(pid) => return,
        None => return say(&words::dolt_left(copy, pid)),
    }
    let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).stderr(Stdio::null()).status();
    let until = Instant::now() + GRACE;
    while alive(pid) {
        if Instant::now() >= until {
            return say(&words::dolt_left(copy, pid));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn is_server(pid: u32) -> bool {
    let line = printed(Command::new("ps").args(["-ww", "-o", "command=", "-p", &pid.to_string()]));
    // Путь к программе может быть с пробелами, поэтому делим по подкоманде.
    line.split_once(" sql-server").is_some_and(|(program, _)| Path::new(program).file_name() == Some("dolt".as_ref()))
}

/// Рабочая папка процесса: в Linux — из `/proc`, в macOS её называет только `lsof`.
fn cwd(pid: u32) -> Option<PathBuf> {
    if let Ok(at) = fs::read_link(format!("/proc/{pid}/cwd")) {
        return Some(at);
    }
    // У службы в PATH может не быть /usr/sbin, а без локали lsof искажает не латиницу.
    let system = Path::new("/usr/sbin/lsof");
    let mut lsof = Command::new(if system.exists() { system } else { Path::new("lsof") });
    lsof.args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"]).env_remove("LC_ALL").env("LC_CTYPE", "en_US.UTF-8");
    printed(&mut lsof).lines().find_map(|l| l.strip_prefix('n')).map(PathBuf::from)
}

fn printed(command: &mut Command) -> String {
    let out = command.stderr(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}
