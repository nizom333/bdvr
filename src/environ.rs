//! Окружение сессий и проверок: только переменные из списка. Всё остальное в окружении человека —
//! токены и ключи, которые им не нужны, а инструкция из текста задачи или кода могла бы их взять.
//!
//! Это не изоляция: домашняя папка и ключи в файлах по-прежнему доступны.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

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

fn committed(project: &Path) -> Option<(String, String)> {
    dotdir::names(FILE).into_iter().find_map(|path| {
        let show = ["show", &format!("HEAD:./{path}")];
        let out = Command::new("git").args(INERT).arg("-C").arg(project).args(show).output().ok()?;
        out.status.success().then(|| (path, String::from_utf8_lossy(&out.stdout).into_owned()))
    })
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
}
