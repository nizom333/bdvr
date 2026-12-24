//! Окружение сессий и проверок: только переменные из списка. Всё остальное в окружении человека —
//! токены и ключи, которые им не нужны, а инструкция из текста задачи или кода могла бы их взять.
//!
//! Это не изоляция: домашняя папка и ключи в файлах по-прежнему доступны.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::claude::SWAPS;
use crate::dotdir;
use crate::work::INERT;

/// Имена проекта сверх списка, по одному в строке; `#` — комментарий.
pub const FILE: &str = ".bdvr/env";

/// Что нужно `claude`, `git`, `bd`, Docker и оболочке. `SSH_AUTH_SOCK` здесь нет намеренно: с ним
/// сессия ходила бы на серверы человека его ключами.
const NAMES: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "ZDOTDIR",
    // Их ставит сама оболочка: секретов в них нет, а пустыми они только мешали бы.
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
    "TERM",
    "TERM_PROGRAM",
    "COLORTERM",
    "LANG",
    "BEADS_DIR",
    // Без них `bdvr accept run` внутри сессии ищет проверки не там.
    "XDG_STATE_HOME",
    "XDG_CONFIG_HOME",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    // Сеть за прокси и со своим сертификатом: без них claude не дойдёт до API.
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
];

/// Сколько действует список, прочитанный для опроса.
const FRESH: Duration = Duration::from_secs(60);

const PREFIXES: &[&str] =
    &["LC_", "CLAUDE_", "ANTHROPIC_", "DOCKER_", "BD_", "BEADS_", "GIT_AUTHOR_", "GIT_COMMITTER_"];

/// Имена, которые проект добавил в `FILE`. Только из коммита: правку в папке сессия сделала бы
/// сама и выдала бы следующим любой токен. Не прочиталось — ничего сверх списка.
pub fn added(project: &Path) -> Vec<String> {
    let text = committed(project).map(|(_, text)| text).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_owned).collect()
}

/// Путь действующего списка, а нет его — тот, где его завести.
pub fn file(project: &Path) -> String {
    committed(project).map_or_else(|| FILE.to_owned(), |(path, _)| path)
}

/// Тот же список, но не свежее минуты: для команд, которые очередь зовёт каждые несколько секунд, — о сессиях
/// и лимитах. Новой сессии и проверке нужен сегодняшний, `added`.
pub fn known(project: &Path) -> Vec<String> {
    static KNOWN: Mutex<BTreeMap<PathBuf, (Instant, Vec<String>)>> = Mutex::new(BTreeMap::new());
    let mut all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, names)) = all.get(project).filter(|(at, _)| at.elapsed() < FRESH) {
        return names.clone();
    }
    let names = added(project);
    all.insert(project.to_owned(), (Instant::now(), names.clone()));
    names
}

/// Первый из двух путей списка, который есть в коммите, и его текст. Оба спрашивают одним вызовом: список
/// читают перед каждой сессией и проверкой, а нет его чаще всего ни под одним именем.
fn committed(project: &Path) -> Option<(String, String)> {
    let paths = dotdir::names(FILE);
    let mut git = Command::new("git");
    git.args(INERT).arg("-C").arg(project).args(["cat-file", "--batch"]);
    let mut child = git.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let asked: String = paths.iter().map(|path| format!("HEAD:./{path}\n")).collect();
    // Не git-папка — программа вышла, не дочитав: ответа тогда нет, и это видно ниже.
    let _ = child.stdin.take()?.write_all(asked.as_bytes());
    let out = child.wait_with_output().ok()?.stdout;
    let mut rest = out.as_slice();
    for path in paths {
        let end = rest.iter().position(|b| *b == b'\n')?;
        let head = String::from_utf8_lossy(&rest[..end]).into_owned();
        rest = &rest[end + 1..];
        // «отпечаток blob длина», за ним текст и перевод строки; нет файла — одна строка со словом missing.
        if let [_, kind, size] = head.split(' ').collect::<Vec<_>>()[..]
            && let Ok(size) = size.parse::<usize>()
        {
            if kind == "blob" {
                return Some((path, String::from_utf8_lossy(rest.get(..size)?).into_owned()));
            }
            rest = rest.get(size + 1..)?;
        }
    }
    None
}

fn passes(name: &str, added: &[String]) -> bool {
    // Подмены моделей по приставке прошли бы, а с ними и цена уровня задачи стала бы другой.
    let listed = !SWAPS.contains(&name) && (NAMES.contains(&name) || PREFIXES.iter().any(|p| name.starts_with(p)));
    listed || added.iter().any(|a| a == name)
}

/// Оставляет команде из своего окружения только переменные списка и `added`. Звать до своих `env`.
pub fn limit(cmd: &mut Command, added: &[String]) {
    cmd.env_clear();
    cmd.envs(std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(|n| passes(n, added))));
}

/// Имена переменных своего окружения, которых сессия не получит.
pub fn withheld(added: &[String]) -> Vec<String> {
    let mut names: Vec<String> = std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| !name.to_str().is_some_and(|n| passes(n, added)))
        .map(OsString::into_string)
        .map(|n| n.unwrap_or_else(|raw| raw.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}

/// Имена переменных, с которыми запустится команда после `limit`.
pub fn passed(cmd: &Command) -> Vec<String> {
    let mut names: Vec<String> =
        cmd.get_envs().filter(|(_, v)| v.is_some()).map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn list_takes_what_tools_need_and_what_the_project_added() {
        let added = vec!["CARGO_HOME".to_owned()];
        for name in ["PATH", "HOME", "BEADS_DIR", "LC_CTYPE", "ANTHROPIC_API_KEY", "DOCKER_HOST", "CARGO_HOME"] {
            assert!(passes(name, &added), "{name}");
        }
        for name in ["SSH_AUTH_SOCK", "GITHUB_TOKEN", "AWS_SECRET_ACCESS_KEY", "PATHX", "GIT_ASKPASS"] {
            assert!(!passes(name, &added), "{name}");
        }
    }

    #[test]
    fn project_names_come_from_the_commit_one_per_line() {
        let dir = tempfile::tempdir().unwrap();
        assert!(added(dir.path()).is_empty(), "файла нет");
        assert_eq!(file(dir.path()), ".bdvr/env");
        fs::create_dir(dir.path().join(".bdv")).unwrap();
        fs::write(dir.path().join(".bdv/env"), "# для сборки\n CARGO_HOME \n\nGOPATH\n").unwrap();
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
            assert!(Command::new("git").arg("-C").arg(dir.path()).args(who).args(args).status().unwrap().success());
        };
        git(&["init", "-q"]);
        assert!(added(dir.path()).is_empty(), "незакоммиченный не в счёт");
        git(&["add", "."]);
        git(&["commit", "-qm", "список"]);
        fs::write(dir.path().join(".bdv/env"), "GITHUB_TOKEN\n").unwrap();
        assert_eq!(added(dir.path()), ["CARGO_HOME", "GOPATH"]);
        assert_eq!(file(dir.path()), ".bdv/env");

        fs::create_dir(dir.path().join(".bdvr")).unwrap();
        fs::write(dir.path().join(".bdvr/env"), "NVM_DIR\n").unwrap();
        assert_eq!(file(dir.path()), ".bdv/env", "незакоммиченный новый старого не заменяет");
        git(&["add", ".bdvr"]);
        git(&["commit", "-qm", "новая папка"]);
        assert_eq!((added(dir.path()), file(dir.path())), (vec!["NVM_DIR".to_owned()], ".bdvr/env".to_owned()));
    }

    #[test]
    fn a_poll_takes_the_list_it_read_before_and_a_session_the_present_one() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
            assert!(Command::new("git").arg("-C").arg(dir.path()).args(who).args(args).status().unwrap().success());
        };
        git(&["init", "-q"]);
        fs::create_dir(dir.path().join(".bdvr")).unwrap();
        for (name, polled) in [("ONE", "ONE"), ("TWO", "ONE")] {
            fs::write(dir.path().join(".bdvr/env"), name).unwrap();
            git(&["add", "."]);
            git(&["commit", "-qm", name]);
            assert_eq!((added(dir.path()), known(dir.path())), (vec![name.to_owned()], vec![polled.to_owned()]));
        }
    }
}
