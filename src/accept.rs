//! Приёмочные проверки задачи: что должно работать, записано до кода и не тем, кто его пишет.
//!
//! Проверка — sh-скрипт. Код 0 — поведение есть, 1 — его нет, любой другой — сломана она сама,
//! и это вопрос к человеку. Пишет их `bdv accept add`, и лежат они в папке bdv, вне проекта:
//! тот, кого проверяют, их не правит и не коммитит.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};

use crate::proc::{self, Cmd};

const ONE: Duration = Duration::from_secs(5 * 60);

/// Первая строка проверки: поведение словами.
const WHAT: &str = "# what: ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub what: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Works,
    Missing,
    /// Проверка не смогла проверить; `None` — не уложилась в срок.
    Broken(Option<i32>),
}

/// Папка проверок всех проектов.
pub fn root(home: &Path) -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME").filter(|s| !s.is_empty());
    state.map_or_else(|| home.join(".local/state"), PathBuf::from).join("bdv/accept")
}

/// Проверки задачи по имени. Их нет — пусто; не читаются — ошибка, а не «проверять нечего».
pub fn list(root: &Path, project: &Path, issue: &str) -> Result<Vec<Check>> {
    let dir = dir(root, project, issue);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut all = Vec::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("не прочитать {}", dir.display()))? {
        let path = entry?.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if path.extension().is_none_or(|e| e != "sh") || name.starts_with('.') {
            continue;
        }
        let body = fs::read(&path).with_context(|| format!("не прочитать {}", path.display()))?;
        let body = String::from_utf8_lossy(&body);
        let what = body.lines().next().and_then(|l| l.strip_prefix(WHAT)).unwrap_or(&name).to_owned();
        all.push(Check { name, what, path });
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(all)
}

impl Check {
    /// Запускает проверку в папке `at`; вывод — в `log`. `clean` — это копия задачи, а не папка
    /// человека: оставленные проверкой файлы и правки снимаются, иначе их сочли бы работой задачи.
    pub fn run(&self, at: &Path, env: &[(String, String)], log: &Path, clean: bool) -> Result<Answer> {
        let before = untracked(at);
        let tmp = log.with_extension("tmp");
        fs::create_dir_all(&tmp)?;
        let own = [("BDV_TMP".into(), Some(tmp.clone().into_os_string()))];
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![self.path.display().to_string()],
            env: env.iter().map(|(k, v)| (k.clone(), Some(v.into()))).chain(own).collect(),
            dir: at.to_owned(),
            timeout: ONE,
        };
        let code = proc::logged(&cmd, log);
        if clean {
            for left in untracked(at).iter().filter(|f| !before.contains(f)) {
                let _ = fs::remove_file(at.join(left));
            }
            git(at, &["checkout", "--", "."])?;
        }
        let _ = fs::remove_dir_all(&tmp);
        Ok(match code? {
            Some(0) => Answer::Works,
            Some(1) => Answer::Missing,
            other => Answer::Broken(other),
        })
    }
}

/// Файлы папки, которых git не знает.
fn untracked(at: &Path) -> Vec<String> {
    let out = git(at, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    out.split('\0').filter(|f| !f.is_empty()).map(str::to_owned).collect()
}

fn git(at: &Path, args: &[&str]) -> Result<String> {
    proc::run(&Cmd {
        program: "git".into(),
        args: args.iter().map(ToString::to_string).collect(),
        env: Vec::new(),
        dir: at.to_owned(),
        timeout: Duration::from_secs(60),
    })
}

/// Папка проверок задачи: имена те же, что даёт им bdv.
pub fn dir(root: &Path, project: &Path, issue: &str) -> PathBuf {
    let project = project.canonicalize().unwrap_or_else(|_| project.to_owned());
    let hash = |text: &str, n: usize| sha1(text.as_bytes())[..n].iter().map(|b| format!("{b:02x}")).collect::<String>();
    let base = project.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let base = match plain(&base).trim_matches('-') {
        "" => "project".to_owned(),
        name => name.to_owned(),
    };
    let mut name = plain(issue).trim_matches(['.', '-']).to_owned();
    if name != issue {
        name = format!("{name}-{}", hash(issue, 3));
    }
    root.join(format!("{base}-{}", hash(&project.display().to_string(), 4))).join(name)
}

/// Чужие знаки подряд — один дефис.
fn plain(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let good = c.is_ascii_alphanumeric() || "._-".contains(c);
        if good {
            out.push(c);
        } else if !out.ends_with('\u{0}') {
            out.push('\u{0}');
        }
    }
    out.replace('\u{0}', "-")
}

/// SHA-1 по RFC 3174. Только для имён папок, которые так назвал bdv: ради них библиотека не нужна.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut all = data.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0);
    }
    all.extend((data.len() as u64 * 8).to_be_bytes());
    for block in all.chunks(64) {
        let mut w = [0u32; 80];
        for (i, b) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5A82_7999),
                1 => (b ^ c ^ d, 0x6ED9_EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (sum, x) in h.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(x);
        }
    }
    let mut out = [0; 20];
    for (to, word) in out.chunks_mut(4).zip(h) {
        to.copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_named_like_bdv_names_them() {
        // Настоящая папка, которую создал bdv accept add.
        let at = dir(Path::new("/r"), Path::new("/Users/nizom/Documents/products/ai-getaway"), "ai-getaway-213.1.7");
        assert_eq!(at, Path::new("/r/ai-getaway-a6162f16/ai-getaway-213.1.7"));
        // Примеры из RFC 3174.
        assert_eq!(sha1(b"abc")[..4], [0xA9, 0x99, 0x3E, 0x36]);
        assert_eq!(sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")[..4], [0x84, 0x98, 0x3E, 0x44]);
    }
}
