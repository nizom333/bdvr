//! Буфер обмена: копирует `pbcopy`, а без него — управляющая строка OSC 52, которую исполняет сам терминал;
//! картинку из него берёт `osascript`.

use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};

use crate::proc::{self, Cmd};
use crate::words;

/// Картинка из буфера обмена: терминал её не передаёт, поэтому её отдаёт `program` (`osascript`)
/// строкой `«data PNGf8950…»`.
pub fn picture(program: &str) -> Result<Vec<u8>> {
    let ask = Cmd {
        program: program.into(),
        args: vec!["-e".into(), "the clipboard as «class PNGf»".into()],
        only: None,
        env: vec![],
        dir: "/".into(),
        timeout: Duration::from_secs(10),
    };
    let done = proc::output(&ask).context(words::SHOT_NOT_TAKEN)?;
    if done.code != Some(0) {
        // Этим кодом AppleScript отвечает, когда картинки в буфере нет.
        if done.err.contains("-1700") {
            bail!(words::NO_PICTURE);
        }
        return Err(proc::failed(&ask, &done).context(words::SHOT_NOT_TAKEN));
    }
    let data = done.out.trim().strip_prefix("«data PNGf").and_then(|d| d.strip_suffix('»'));
    data.and_then(unhex).ok_or_else(|| anyhow!(words::SHOT_NOT_TAKEN))
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| char::from(c).to_digit(16);
    let byte = |pair: &[u8]| match pair {
        [high, low] => u8::try_from(digit(*high)? * 16 + digit(*low)?).ok(),
        _ => None,
    };
    text.as_bytes().chunks(2).map(byte).collect()
}

/// Отдаёт `text` программе `program`; не запустилась или отказала — просит терминал.
pub fn copy(mut program: Command, text: &str, terminal: &mut dyn Write) -> io::Result<()> {
    if fed(&mut program, text) {
        return Ok(());
    }
    write!(terminal, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
    terminal.flush()
}

fn fed(program: &mut Command, text: &str) -> bool {
    let Ok(mut child) = program.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    // Труба закрывается вместе с `stdin`: иначе программа ждала бы продолжения.
    let written = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
    child.wait().is_ok_and(|status| status.success()) && written
}

/// Ради одной строки из десятка байт отдельная библиотека не нужна.
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let all = (0..3).fold(0u32, |all, i| all << 8 | u32::from(chunk.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            let six = (all >> (18 - 6 * i)) as usize & 63;
            out.push(if i <= chunk.len() { char::from(ABC[six]) } else { '=' });
        }
    }
    out
}
