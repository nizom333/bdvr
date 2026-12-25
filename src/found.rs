//! Находки ручной проверки: то, что человек заметил и записал подряд, до разбора. Не задачи: в
//! списке задач и в очереди их нет, лежат на доске проекта.

use std::fs::{self, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::board::Board;
use crate::proc::{self, Cmd};
use crate::{bug, places, words};

/// Больше этого снимок не берётся.
pub const LIMIT: u64 = 20 * 1024 * 1024;
/// Длинная сторона, до которой уменьшается большой снимок.
const SIDE: u32 = 2000;
/// Папка снимков в папке данных проекта.
pub const SHOTS: &str = "shots";
const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Снимок на доске: сам файл лежит рядом с ней.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub path: PathBuf,
    pub size: u64,
    pub hash: String,
}

/// Принятый, но ещё не записанный снимок. Держится в памяти: исходный файл могут удалить, а на диске
/// брошенный черновик было бы нечем отличить от убранной находки.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    bytes: Vec<u8>,
    extension: &'static str,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}, {} байт)", self.extension, self.bytes.len())
    }
}

/// Картинка ли это: по первым байтам, не по имени файла.
pub fn image(bytes: Vec<u8>) -> Result<Image> {
    ensure!(bytes.len() as u64 <= LIMIT, words::SHOT_BIG);
    let extension = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => bail!(words::SHOT_NOT_PICTURE),
    };
    Ok(Image { bytes, extension })
}

/// Читает снимок из файла.
pub fn open(file: &Path) -> Result<Image> {
    let read = || {
        let meta = fs::metadata(file)?;
        // Канал или устройство читались бы без конца.
        ensure!(meta.is_file(), words::SHOT_NOT_PICTURE);
        ensure!(meta.len() <= LIMIT, words::SHOT_BIG);
        image(fs::read(file)?)
    };
    read().with_context(|| words::shot_refused(file))
}

/// Пути картинок, если вставлено только это: так терминал передаёт перетащенные файлы.
pub fn dropped(pasted: &str) -> Option<Vec<PathBuf>> {
    let whole = pasted.trim();
    if let Some(one) = picture_file(whole) {
        return Some(vec![one]);
    }
    let paths: Option<Vec<PathBuf>> = unquoted(whole)?.iter().map(|word| picture_file(word)).collect();
    paths.filter(|all| !all.is_empty())
}

fn picture_file(path: &str) -> Option<PathBuf> {
    let path = match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None => PathBuf::from(path),
    };
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    (path.is_absolute() && EXTENSIONS.contains(&extension.as_str()) && path.is_file()).then_some(path)
}

/// Слова строки с кавычками и `\`, как их понимает оболочка; `None` — кавычка не закрыта.
fn unquoted(line: &str) -> Option<Vec<String>> {
    let (mut words, mut word, mut quote) = (Vec::new(), String::new(), None);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '\\') => word.extend(chars.next()),
            // Только ASCII: в именах снимков macOS есть неразрывный пробел, его не экранируют.
            (None, ' ' | '\t' | '\r' | '\n') => words.extend(Some(std::mem::take(&mut word)).filter(|w| !w.is_empty())),
            _ => word.push(c),
        }
    }
    words.extend(Some(word).filter(|w| !w.is_empty()));
    quote.is_none().then_some(words)
}

/// Кладёт снимок в папку доски `board`; тот же самый второй раз не пишет. `sips` уменьшает большой:
/// где его нет или он отказал, снимок остаётся как есть.
fn keep(board: &Path, image: &Image, sips: &Path) -> Result<Picture> {
    let dir = board.join(SHOTS);
    let made = fs::create_dir_all(&dir).and_then(|()| fs::set_permissions(&dir, Permissions::from_mode(0o700)));
    made.with_context(|| format!("не создать {}", dir.display()))?;
    // Имя по исходным байтам: уменьшенную копию не пересчитать так же.
    let name = hex(&image.bytes);
    let stored = EXTENSIONS.iter().map(|e| dir.join(format!("{name}.{e}"))).find(|file| file.is_file());
    let path = match stored {
        Some(path) => path,
        None => {
            let new = dir.join(format!("{name}.new{}.{}", std::process::id(), image.extension));
            let written = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&new)
                .and_then(|mut file| file.write_all(&image.bytes));
            written.with_context(|| format!("не записать {}", new.display()))?;
            let (made, extension) = match shrunk(sips, &new, image.extension) {
                Some(small) => {
                    fs::remove_file(&new)?;
                    small
                }
                None => (new, image.extension),
            };
            let path = dir.join(format!("{name}.{extension}"));
            fs::set_permissions(&made, Permissions::from_mode(0o600))?;
            fs::rename(&made, &path).with_context(|| format!("не записать {}", path.display()))?;
            path
        }
    };
    let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
    Ok(Picture { path, size: bytes.len() as u64, hash: hex(&bytes) })
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Уменьшенная копия рядом с `file`, если сторона длиннее `SIDE`.
fn shrunk(sips: &Path, file: &Path, extension: &'static str) -> Option<(PathBuf, &'static str)> {
    let run = |args: Vec<String>| {
        let program = sips.display().to_string();
        let dir = file.parent()?.to_owned();
        proc::run(&Cmd { program, args, only: None, env: vec![], dir, timeout: Duration::from_secs(60) }).ok()
    };
    let from = file.display().to_string();
    let ask = ["-g", "pixelWidth", "-g", "pixelHeight"].map(str::to_owned);
    let said = run(ask.into_iter().chain([from.clone()]).collect())?;
    let side = said.lines().filter_map(|l| l.trim().strip_prefix("pixel")?.split_once(": ")?.1.parse::<u32>().ok());
    // `-Z` маленький снимок увеличил бы.
    if side.max()? <= SIDE {
        return None;
    }
    // webp `sips` читает, но не пишет.
    let (extension, format): (_, &[&str]) =
        if extension == "webp" { ("png", &["-s", "format", "png"]) } else { (extension, &[]) };
    let to = file.with_extension(format!("small.{extension}"));
    let mut args: Vec<String> = format.iter().map(|a| (*a).to_owned()).collect();
    args.extend(["-Z".into(), SIDE.to_string(), from, "--out".into(), to.display().to_string()]);
    let made = run(args).is_some() && fs::metadata(&to).is_ok_and(|m| m.len() > 0);
    if !made {
        let _ = fs::remove_file(&to);
    }
    made.then_some((to, extension))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Номер с доски; убранный второй раз не выдаётся.
    pub id: u64,
    pub at: Timestamp,
    pub text: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shots: Vec<Picture>,
}

/// Записывает находку, замеченную в папке `dir`, и отдаёт её номер; пустую, без текста и снимков, не записывает.
/// Текст чистится, как у `bdvr bug`: дальше он пойдёт в задачу.
pub fn add(board: &Board, dir: &Path, text: &str, shots: &[Image], sips: &Path, now: Timestamp) -> Result<Option<u64>> {
    let text = bug::said(text);
    if text.is_empty() && shots.is_empty() {
        return Ok(None);
    }
    let git = |args: &[&str]| places::git(dir, args).pop().map(|l| bug::redact(&bug::clean(&l)));
    let shots = shots.iter().map(|image| keep(board.dir(), image, sips)).collect::<Result<_>>()?;
    let finding = Finding {
        id: 0,
        at: now,
        text,
        branch: git(&["symbolic-ref", "--short", "-q", "HEAD"]),
        commit: git(&["rev-parse", "--short", "-q", "--verify", "HEAD"]),
        shots,
    };
    board.add_found(finding).map(Some)
}
