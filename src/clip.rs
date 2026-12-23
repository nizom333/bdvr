//! Буфер обмена: `pbcopy`, а без него — управляющая строка OSC 52, которую исполняет сам терминал.

use std::io::{self, Write};
use std::process::{Command, Stdio};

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
