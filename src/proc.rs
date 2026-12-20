//! Запуск внешних программ: с окружением, папкой и сроком.

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// Сколько ждать вывода после выхода программы: её потомок может держать трубу открытой.
const DRAIN: Duration = Duration::from_millis(500);

#[derive(Debug, Clone)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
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
#[derive(Debug)]
pub struct Done {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Идёт ли процесс.
pub fn alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Выполняет команду и возвращает её stdout. Ошибка несёт первую строку stderr.
pub fn run(c: &Cmd) -> Result<String> {
    let done = output(c)?;
    if done.code != Some(0) {
        let line = first_line(&done.err).or_else(|| first_line(&done.out)).unwrap_or("без сообщения");
        bail!("{}: {line}", c.program);
    }
    Ok(done.out)
}

/// Выполняет команду, вывод которой идёт в файл `log`; возвращает код выхода, а с `None` — срок
/// вышел. Тогда убивается и всё, что она запустила: иначе оно держало бы порты и базу.
pub fn logged(c: &Cmd, log: &Path) -> Result<Option<i32>> {
    let file = File::create(log).with_context(|| format!("не создать {}", log.display()))?;
    let mut cmd = c.command();
    cmd.stdin(Stdio::null()).stdout(file.try_clone()?).stderr(file).process_group(0);
    let mut child = cmd.spawn().with_context(|| format!("не запускается {}", c.program))?;
    let deadline = Instant::now() + c.timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            // Убитая сигналом — тоже провал: коды выше 128 так и читаются.
            return Ok(Some(status.code().unwrap_or(128)));
        }
        if Instant::now() >= deadline {
            let group = format!("-{}", child.id());
            Command::new("kill").args(["-KILL", "--", &group]).stderr(Stdio::null()).status()?;
            child.wait()?;
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Выполняет команду до конца; ненулевой код — не ошибка.
pub fn output(c: &Cmd) -> Result<Done> {
    fed(c, None)
}

/// То же, но с вводом: длинный текст аргументом не передать.
pub fn fed(c: &Cmd, input: Option<String>) -> Result<Done> {
    let mut cmd = c.command();
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().with_context(|| format!("не запускается {}", c.program))?;
    if let (Some(mut pipe), Some(text)) = (child.stdin.take(), input) {
        // В своём потоке: программа может начать отвечать, не дочитав. Не дочитала — её дело.
        thread::spawn(move || pipe.write_all(text.as_bytes()));
    }
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let deadline = Instant::now() + c.timeout;
    let status: ExitStatus = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            bail!("{} не ответила за {} с", c.program, c.timeout.as_secs());
        }
        thread::sleep(Duration::from_millis(10));
    };
    Ok(Done { code: status.code(), out: collect(&out), err: collect(&err) })
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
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

fn collect(rx: &Receiver<Vec<u8>>) -> String {
    let mut all = Vec::new();
    while let Ok(part) = rx.recv_timeout(DRAIN) {
        all.extend(part);
    }
    String::from_utf8_lossy(&all).into_owned()
}

pub fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}
