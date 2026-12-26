//! Запуск внешних программ: с окружением, папкой и сроком.

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};

use crate::environ;

/// Сколько ждать вывода после выхода программы: её потомок может держать трубу открытой. Там, где вывод нужен весь, его
/// ждут до срока самой программы.
const DRAIN: Duration = Duration::from_millis(500);

/// Как часто смотреть, не пора ли прервать программу, пока она молчит.
const LOOK: Duration = Duration::from_millis(10);

const PS_TIME: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
    /// `Some` — из своего окружения только список `environ` и эти имена: так запускаются сессии и
    /// проверки. `None` — всё своё окружение.
    pub only: Option<Vec<String>>,
    /// Переменные поверх своего окружения; `None` — убрать.
    pub env: Vec<(String, Option<OsString>)>,
    pub dir: PathBuf,
    pub timeout: Duration,
}

impl Cmd {
    /// Команда с её папкой и окружением; ввод и вывод — как у нас.
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args).current_dir(&self.dir);
        if let Some(added) = &self.only {
            environ::limit(&mut cmd, added);
        }
        for (key, value) in &self.env {
            match value {
                Some(v) => cmd.env(key, v),
                None => cmd.env_remove(key),
            };
        }
        cmd
    }
}

/// Чем закончилась программа; `code: None` — её убил сигнал.
#[derive(Debug, Clone)]
pub struct Done {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// То же, но вывод как есть: содержимое файлов — не всегда текст.
pub struct Raw {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// Дочитан ли `out` до конца.
    whole: bool,
}

impl From<Raw> for Done {
    fn from(raw: Raw) -> Self {
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Self { code: raw.code, out: text(&raw.out), err: text(&raw.err) }
    }
}

/// Идёт ли процесс.
pub fn alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Есть ли среди потомков процесса `pid` команда, в строке запуска которой встречается `what`.
pub fn under(pid: u32, what: &str) -> Result<bool> {
    let list = run(&Cmd {
        program: "ps".into(),
        args: vec!["-axwwo".into(), "pid=,ppid=,command=".into()],
        only: None,
        env: Vec::new(),
        dir: "/".into(),
        timeout: PS_TIME,
    })?;
    let all: Vec<(u32, u32, &str)> = list
        .lines()
        .filter_map(|l| {
            let (pid, rest) = l.trim_start().split_once(' ')?;
            let (parent, command) = rest.trim_start().split_once(' ')?;
            Some((pid.parse().ok()?, parent.parse().ok()?, command))
        })
        .collect();
    let mut family = vec![pid];
    let mut at = 0;
    while let Some(&parent) = family.get(at) {
        for (child, _, command) in all.iter().filter(|(_, p, _)| *p == parent) {
            if command.contains(what) {
                return Ok(true);
            }
            // Процесс 0 у некоторых систем — родитель самому себе.
            if !family.contains(child) {
                family.push(*child);
            }
        }
        at += 1;
    }
    Ok(false)
}

/// Выполняет команду и возвращает её stdout. Ошибка несёт первую строку stderr.
pub fn run(c: &Cmd) -> Result<String> {
    let done = output(c)?;
    if done.code != Some(0) {
        return Err(failed(c, &done));
    }
    Ok(done.out)
}

/// Ошибка команды, закончившейся не нулём.
pub fn failed(c: &Cmd, done: &Done) -> anyhow::Error {
    let line = first_line(&done.err).or_else(|| first_line(&done.out)).unwrap_or("без сообщения");
    anyhow!("{}: {line}", c.program)
}

/// Выполняет команду, вывод которой идёт в файл `log`; возвращает код выхода, а с `None` — срок
/// вышел. Тогда убивается и всё, что она запустила: иначе оно держало бы порты и базу.
pub fn logged(c: &Cmd, log: &Path) -> Result<Option<i32>> {
    stoppable(c, log, &AtomicBool::new(false))
}

/// То же, но её можно остановить флагом `stop`: тогда ошибка.
pub fn stoppable(c: &Cmd, log: &Path, stop: &AtomicBool) -> Result<Option<i32>> {
    let file = File::create(log).with_context(|| format!("не создать {}", log.display()))?;
    let mut cmd = c.command();
    cmd.stdin(Stdio::null()).stdout(file.try_clone()?).stderr(file).process_group(0);
    let mut child = cmd.spawn().with_context(|| format!("не запускается {}", c.program))?;
    // Своя группа переживёт убитую очередь: следующая найдёт её по этому файлу.
    let _ = std::fs::write(pid_file(log), child.id().to_string());
    // Срок по `Instant`, а не по часам: во сне компьютера он не идёт [замер 23.12.2026: macOS,
    // `CLOCK_UPTIME_RAW`], и сон посреди проверки проекта её не обрывает.
    let deadline = Instant::now() + c.timeout;
    // При ошибке файл остаётся: по нему программу остановит следующая очередь.
    let ended = loop {
        if let Some(status) = child.try_wait()? {
            break Some(code(status));
        }
        if stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
            end_group(&mut child, GRACE)?;
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let _ = std::fs::remove_file(pid_file(log));
    ensure!(ended.is_some() || !stop.load(Ordering::SeqCst), "{} остановлен", c.program);
    Ok(ended)
}

fn pid_file(log: &Path) -> PathBuf {
    log.with_extension("pid")
}

/// Доводит до конца программу, брошенную прежним процессом очереди после kill -9: она в своей
/// группе и его пережила. Номер группы — из файла рядом с логом; группу, чей вожак не `mark`,
/// не трогает: номер мог достаться другой программе. `true` — было кого останавливать.
pub fn end_orphan(log: &Path, mark: &str) -> Result<bool> {
    let file = pid_file(log);
    let Ok(text) = std::fs::read_to_string(&file) else { return Ok(false) };
    let _ = std::fs::remove_file(&file);
    let Ok(pid) = text.trim().parse::<u32>() else { return Ok(false) };
    let pid = pid.to_string();
    let leader = Command::new("ps").args(["-o", "command=", "-p", &pid]).output()?;
    if !String::from_utf8_lossy(&leader.stdout).contains(mark) {
        return Ok(false);
    }
    let group = format!("-{pid}");
    let signal = |s: &str| Command::new("kill").args([s, "--", &group]).stderr(Stdio::null()).status();
    let alive = || Command::new("kill").args(["-0", &pid]).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    signal("-TERM")?;
    let until = Instant::now() + GRACE;
    while alive() && Instant::now() < until {
        thread::sleep(Duration::from_millis(50));
    }
    signal("-KILL")?;
    Ok(true)
}

/// Код выхода; убитая сигналом — как в оболочке, 128 + сигнал: 137 — SIGKILL, 139 — SIGSEGV.
fn code(status: ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// Сколько ждать, пока остановленная программа уберёт за собой: стенды Docker снимают её trap.
const GRACE: Duration = Duration::from_secs(30);

/// То же для команды, не ответившей в срок: `claude` и `bd` стендов не снимают, а очередь их ждёт.
const SHORT_GRACE: Duration = Duration::from_secs(2);

/// Просит всю группу закончить, а не успевшую — убивает.
fn end_group(child: &mut std::process::Child, grace: Duration) -> Result<()> {
    let group = format!("-{}", child.id());
    let signal = |s: &str| Command::new("kill").args([s, "--", &group]).stderr(Stdio::null()).status();
    signal("-TERM")?;
    let until = Instant::now() + grace;
    while child.try_wait()?.is_none() && Instant::now() < until {
        thread::sleep(Duration::from_millis(50));
    }
    // Вожак мог выйти, а его потомки — нет.
    signal("-KILL")?;
    child.wait()?;
    Ok(())
}

/// Выполняет команду до конца; ненулевой код — не ошибка.
pub fn output(c: &Cmd) -> Result<Done> {
    fed(c, None)
}

/// То же, но с вводом: длинный текст аргументом не передать.
pub fn fed(c: &Cmd, input: Option<String>) -> Result<Done> {
    fed_unless(c, input, &AtomicBool::new(false))
}

/// То же, но команду можно прервать флагом `stop`: тогда ошибка.
pub fn fed_unless(c: &Cmd, input: Option<String>, stop: &AtomicBool) -> Result<Done> {
    held(c, input, stop, DRAIN).map(Done::from)
}

/// То же с выводом в байтах, и только со всем: по части списка судить нельзя.
pub fn raw(c: &Cmd, input: String) -> Result<Raw> {
    let raw = held(c, Some(input), &AtomicBool::new(false), c.timeout)?;
    ensure!(raw.whole, "{}: вывод не дочитан", c.program);
    Ok(raw)
}

/// То же, что `run`, но команду можно прервать флагом `stop`: тогда ошибка.
pub fn run_unless(c: &Cmd, stop: &AtomicBool) -> Result<String> {
    let done = Done::from(held(c, None, stop, DRAIN)?);
    if done.code != Some(0) {
        return Err(failed(c, &done));
    }
    Ok(done.out)
}

/// `drain` — сколько ждать вывода после выхода программы.
fn held(c: &Cmd, input: Option<String>, stop: &AtomicBool, drain: Duration) -> Result<Raw> {
    ensure!(!stop.load(Ordering::SeqCst), "{} остановлен", c.program);
    let mut cmd = c.command();
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    // Своя группа: по сроку вместе с программой снимается всё, что она запустила.
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    let mut child = cmd.spawn().with_context(|| format!("не запускается {}", c.program))?;
    if let (Some(mut pipe), Some(text)) = (child.stdin.take(), input) {
        // В своём потоке: программа может начать отвечать, не дочитав. Не дочитала — её дело.
        thread::spawn(move || pipe.write_all(text.as_bytes()));
    }
    // Оба вывода закрыты — программа кончилась или вот-вот кончится. Ждём этого, а не следующего взгляда: git
    // отвечает за 8 мс [`docs/RESEARCH.md`, 24.12.2026], и сон по 10 мс растягивал каждый из сотен его вызовов.
    let (open, closed) = mpsc::channel();
    let out = reader(child.stdout.take(), open.clone());
    let err = reader(child.stderr.take(), open);
    let deadline = Instant::now() + c.timeout;
    let mut nap = Duration::from_micros(200);
    let status: ExitStatus = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if stop.load(Ordering::SeqCst) {
            end_group(&mut child, SHORT_GRACE)?;
            bail!("{} остановлен", c.program);
        }
        if Instant::now() >= deadline {
            end_group(&mut child, SHORT_GRACE)?;
            bail!("{} не ответила за {} с", c.program, c.timeout.as_secs());
        }
        if closed.recv_timeout(LOOK) == Err(RecvTimeoutError::Disconnected) {
            thread::sleep(nap);
            nap = LOOK.min(nap * 2);
        }
    };
    let (out, whole) = collect(&out, drain);
    Ok(Raw { code: status.code(), out, err: collect(&err, DRAIN).0, whole })
}

/// Собирает вывод; `open` держит, пока он не закрыт.
fn reader(pipe: Option<impl Read + Send + 'static>, open: Sender<()>) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let _open = open;
            let mut buf = [0; 16 * 1024];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    rx
}

/// Прочитанное и `true`, если это весь вывод.
fn collect(rx: &Receiver<Vec<u8>>, drain: Duration) -> (Vec<u8>, bool) {
    let mut all = Vec::new();
    // Срок общий: потомок, который всё время пишет, иначе держал бы нас вечно.
    let until = Instant::now() + drain;
    loop {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(part) => all.extend(part),
            Err(ended) => return (all, ended == RecvTimeoutError::Disconnected),
        }
    }
}

pub fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_command_among_descendants_only() {
        let mut child =
            Command::new("sh").args(["-c", "sh -c 'sleep 30; :' bdvr-marker; :"]).process_group(0).spawn().unwrap();
        // Внук появляется не сразу.
        let since = Instant::now();
        while !under(child.id(), "bdvr-marker").unwrap() && since.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(under(std::process::id(), "sleep 30").unwrap(), "внук виден");
        assert!(!under(child.id(), "нет такой команды").unwrap());
        let group = format!("-{}", child.id());
        Command::new("kill").args(["-KILL", "--", &group]).status().unwrap();
        child.wait().unwrap();
        assert!(!under(std::process::id(), "bdvr-marker").unwrap(), "убитых нет");
    }

    #[test]
    fn run_left_by_a_killed_queue_is_ended_and_a_stranger_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let (log, mark) = (dir.path().join("final.log"), dir.path().join("убрано"));
        let script = dir.path().join("final.sh");
        let ready = dir.path().join("готов");
        let text =
            format!("trap 'echo да > {}; exit 1' TERM; : > {}; sleep 30 & wait", mark.display(), ready.display());
        std::fs::write(&script, text).unwrap();
        let mut orphan = Command::new("sh").arg(&script).process_group(0).spawn().unwrap();
        let pid = orphan.id();
        let reaper = thread::spawn(move || orphan.wait());
        std::fs::write(pid_file(&log), format!("{pid}\n")).unwrap();
        appears(&ready);
        assert!(!end_orphan(&log, "другой.sh").unwrap(), "чужую группу не трогает");
        assert!(!pid_file(&log).exists());
        std::fs::write(pid_file(&log), pid.to_string()).unwrap();
        assert!(end_orphan(&log, &script.display().to_string()).unwrap());
        assert!(!reaper.join().unwrap().unwrap().success());
        assert!(mark.exists(), "свои trap он успел выполнить");
        assert!(!end_orphan(&log, "final.sh").unwrap(), "файла больше нет");
    }

    fn sh(dir: &Path, script: &str, timeout: u64) -> Cmd {
        Cmd {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            only: None,
            env: Vec::new(),
            dir: dir.to_owned(),
            timeout: Duration::from_secs(timeout),
        }
    }

    #[test]
    fn late_command_is_ended_with_its_descendants() {
        let dir = tempfile::tempdir().unwrap();
        // Потомок TERM не слушает: его снимает только KILL.
        let script = "trap 'echo да > убрано; exit 1' TERM; (trap '' TERM; exec sleep 30) & echo $! > pid; wait";
        let since = Instant::now();
        let error = output(&sh(dir.path(), script, 3)).unwrap_err();
        assert_eq!(error.to_string(), "sh не ответила за 3 с");
        assert!(since.elapsed() < GRACE, "долгий срок стендов здесь не годится");
        assert!(dir.path().join("убрано").exists(), "сначала просят закончить");
        let pid: u32 = std::fs::read_to_string(dir.path().join("pid")).unwrap().trim().parse().unwrap();
        // Убитого сироту система убирает не сразу.
        let killed = Instant::now();
        while alive(pid) && killed.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(pid), "потомок пережил срок");
    }

    #[test]
    fn answer_in_time_comes_with_its_code_and_both_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let done = fed(&sh(dir.path(), "cat; echo беда >&2; exit 3", 30), Some("ответ\n".into())).unwrap();
        assert_eq!((done.code, done.out.as_str(), done.err.as_str()), (Some(3), "ответ\n", "беда\n"));
    }

    /// По неполному списку файлов ключ в неотправленном не нашёлся бы.
    #[test]
    fn output_in_bytes_is_whole_or_an_error() {
        let dir = tempfile::tempdir().unwrap();
        // Программа выходит сразу, а её потомок пишет дальше.
        let late = |secs, timeout| sh(dir.path(), &format!("echo начало; (sleep {secs}; echo конец) &"), timeout);
        assert_eq!(output(&late(2, 30)).unwrap().out, "начало\n", "конца обычной команды не ждут");
        assert_eq!(raw(&late(1, 30), String::new()).unwrap().out, "начало\nконец\n".as_bytes());
        let error = raw(&late(5, 1), String::new()).err().expect("вывод не кончился в срок");
        assert_eq!(error.to_string(), "sh: вывод не дочитан");
    }

    #[test]
    fn stopped_run_cleans_up_after_itself() {
        let dir = tempfile::tempdir().unwrap();
        let (mark, ready) = (dir.path().join("убрано"), dir.path().join("готов"));
        let script =
            format!("trap 'echo да > {}; exit 1' TERM; : > {}; sleep 60 & wait", mark.display(), ready.display());
        let c = Cmd {
            program: "sh".into(),
            args: vec!["-c".into(), script],
            only: None,
            env: Vec::new(),
            dir: dir.path().to_owned(),
            timeout: Duration::from_secs(60),
        };
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        thread::spawn(move || {
            appears(&ready);
            flag.store(true, Ordering::SeqCst);
        });
        let since = Instant::now();
        assert!(stoppable(&c, &dir.path().join("log"), &stop).is_err(), "остановленный прогон — не ответ о коде");
        assert!(since.elapsed() < Duration::from_secs(50), "ждали не остановки, а конца");
        assert!(mark.exists(), "свои trap он успел выполнить");
    }

    /// Ждёт файл, который пишет сама команда: сон на глаз занятая машина не выдерживает.
    fn appears(file: &Path) {
        let since = Instant::now();
        while !file.exists() && since.elapsed() < Duration::from_secs(60) {
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_command_that_closed_its_output_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let done = output(&sh(dir.path(), "echo начало; exec >&- 2>&-; sleep 0.3; touch конец; exit 7", 60)).unwrap();
        assert_eq!((done.code, done.out.as_str()), (Some(7), "начало\n"));
        assert!(dir.path().join("конец").exists());
    }

    #[test]
    fn a_descendant_that_keeps_writing_does_not_hold_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let since = Instant::now();
        let script = "(for i in $(seq 600); do echo x; sleep 0.1; done) & echo готово";
        assert!(output(&sh(dir.path(), script, 30)).unwrap().out.contains("готово"));
        assert!(since.elapsed() < Duration::from_secs(40), "{:?}", since.elapsed());
    }
}
