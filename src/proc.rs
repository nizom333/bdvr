//! Запуск внешних программ: с окружением, папкой и сроком.

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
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

/// Выполняет команду и возвращает её stdout. Ошибка несёт первую строку stderr.
pub fn run(c: &Cmd) -> Result<String> {
    let mut cmd = Command::new(&c.program);
    cmd.args(&c.args).current_dir(&c.dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (key, value) in &c.env {
        match value {
            Some(v) => cmd.env(key, v),
            None => cmd.env_remove(key),
        };
    }
    let mut child = cmd.spawn().with_context(|| format!("не запускается {}", c.program))?;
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
    let (out, err) = (collect(&out), collect(&err));
    if !status.success() {
        let line = first_line(&err).or_else(|| first_line(&out)).unwrap_or("без сообщения").to_owned();
        bail!("{}: {line}", c.program);
    }
    Ok(out)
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
