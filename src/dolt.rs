//! Серверы Dolt: остановленный сервер основной базы узнаётся по отказу `bd`, а лишние серверы
//! копий останавливаются.
//!
//! `bd` без `BEADS_DIR` поднимает в рабочей копии свой сервер Dolt, и тот переживает её:
//! 23.12.2026 на компьютере было 36 таких серверов, 818 МБ. Перед удалением копии он
//! останавливается, а уже осиротевшие находит `bdvr clean`.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::clean::vanished;
use crate::proc::alive;
use crate::{tasks, words};

/// Чем поднять остановленный сервер. Данных команда не меняет.
pub const RAISE: &str = "bd dolt start";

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
    // Со своим хранилищем серверов у проекта нет, и искать их незачем.
    if tasks::speaking() == tasks::Kind::Own {
        return;
    }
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
    if !terminate(pid) {
        say(&words::dolt_left(copy, pid));
    }
}

/// Сервер базы, проекта которого больше нет.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    pub pid: u32,
    pub project: PathBuf,
    /// Занятая память, в байтах.
    pub memory: u64,
}

/// Осиротевшие серверы всего компьютера: остались от учебных проектов и удалённых копий.
pub fn lost() -> Vec<Lost> {
    let all = printed(Command::new("ps").args(["-axww", "-o", "pid=,rss=,command="]));
    let servers: Vec<(u32, u64)> = all.lines().filter_map(server).collect();
    let pids: Vec<u32> = servers.iter().map(|(pid, _)| *pid).collect();
    let mut at = cwds(&pids);
    let one = |(pid, memory)| {
        // bd запускает сервер в `.beads/dolt` проекта. Другой сервер — не его, и чей он, неизвестно.
        let dir = at.remove(&pid).filter(|dir| dir.ends_with(".beads/dolt"))?;
        let project = dir.ancestors().nth(2)?.to_owned();
        vanished(&project).then_some(Lost { pid, project, memory })
    };
    servers.into_iter().filter_map(one).collect()
}

/// Останавливает `server`, если он и сейчас осиротевший: его номер мог достаться другому процессу, а
/// папка — вернуться. `None` — останавливать уже нечего, `false` — не остановился.
pub fn stop_lost(server: &Lost) -> Option<bool> {
    lost().iter().any(|now| (now.pid, &now.project) == (server.pid, &server.project)).then(|| terminate(server.pid))
}

fn terminate(pid: u32) -> bool {
    let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).stderr(Stdio::null()).status();
    let until = Instant::now() + GRACE;
    while alive(pid) {
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
    true
}

fn is_server(pid: u32) -> bool {
    serves(&printed(Command::new("ps").args(["-ww", "-o", "command=", "-p", &pid.to_string()])))
}

fn serves(command: &str) -> bool {
    // Путь к программе может быть с пробелами, поэтому делим по подкоманде.
    command
        .split_once(" sql-server")
        .is_some_and(|(program, _)| Path::new(program).file_name() == Some("dolt".as_ref()))
}

/// Номер и память сервера из строки `ps -o pid=,rss=,command=`; память там в КиБ.
fn server(line: &str) -> Option<(u32, u64)> {
    let (pid, rest) = line.trim_start().split_once(' ')?;
    let (memory, command) = rest.trim_start().split_once(' ')?;
    serves(command.trim_start()).then_some((pid.parse().ok()?, memory.parse::<u64>().ok()? * 1024))
}

fn cwd(pid: u32) -> Option<PathBuf> {
    cwds(&[pid]).remove(&pid)
}

/// Рабочие папки процессов: в Linux — из `/proc`, в macOS их называет только `lsof`. Один вызов на
/// всех: под нагрузкой он отвечает долго. Удалённую папку тоже называют оба.
fn cwds(pids: &[u32]) -> HashMap<u32, PathBuf> {
    let linux = |pid: &u32| {
        let at = fs::read_link(format!("/proc/{pid}/cwd")).ok()?.to_string_lossy().into_owned();
        Some((*pid, PathBuf::from(at.strip_suffix(" (deleted)").unwrap_or(&at))))
    };
    let known: HashMap<u32, PathBuf> = pids.iter().filter_map(linux).collect();
    if !known.is_empty() || pids.is_empty() {
        return known;
    }
    // У службы в PATH может не быть /usr/sbin, а без локали lsof искажает не латиницу.
    let system = Path::new("/usr/sbin/lsof");
    let mut lsof = Command::new(if system.exists() { system } else { Path::new("lsof") });
    let list = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    lsof.args(["-a", "-p", &list, "-d", "cwd", "-Fn"]).env_remove("LC_ALL").env("LC_CTYPE", "en_US.UTF-8");
    let mut pid = None;
    let mut found = HashMap::new();
    for line in printed(&mut lsof).lines() {
        match line.split_at_checked(1) {
            Some(("p", number)) => pid = number.parse().ok(),
            // Редкие знаки lsof экранирует [проба 24.12.2026: U+200D, мягкий перенос, обратная черта]: такой папки
            // нет, и сервер живого проекта сочли бы осиротевшим.
            Some(("n", at)) if !at.contains('\\') => found.extend(pid.map(|pid| (pid, PathBuf::from(at)))),
            _ => {}
        }
    }
    found
}

fn printed(command: &mut Command) -> String {
    let out = command.stderr(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}
