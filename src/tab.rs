//! Сессия новой вкладкой терминала, в котором работает экран. Умеют tmux и Herdr, как в bdv
//! (`beads-viewer/internal/agent/tab.go`); здесь только команда, запускает её экран.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use crate::proc::Cmd;
use crate::rules::quote;

/// Рисует ли терминал U+E0B4 и U+E0B6 сам, без шрифта: Ghostty (src/font/sprite/draw/powerline.zig),
/// kitty (kitty/decorations.c), WezTerm (настройка `custom_block_glyphs`, по умолчанию включена). iTerm2
/// умеет то же только с «Use built-in Powerline glyphs», а она выключена и из программы не видна.
pub fn draws_round(var: impl Fn(&str) -> Option<String>) -> bool {
    // tmux передаёт знаки тому терминалу, что подключён сейчас, а переменные остались от запуска сервера.
    let is = |name: &str, values: &[&str]| var(name).is_some_and(|v| values.contains(&v.as_str()));
    var("TMUX").is_none_or(|v| v.is_empty())
        && (is("TERM", &["xterm-ghostty", "xterm-kitty"]) || is("TERM_PROGRAM", &["ghostty", "WezTerm"]))
}

/// Как назвать аккаунт `claude` там, где окружение чужое: переменная или её сброс.
fn under(account: Option<&Path>) -> Vec<String> {
    let mut env = vec!["env".to_owned()];
    match account {
        Some(dir) => env.push(format!("CLAUDE_CONFIG_DIR={}", dir.display())),
        None => env.extend(["-u", "CLAUDE_CONFIG_DIR"].map(String::from)),
    }
    env
}

/// Строка для любого другого терминала: в папку проекта и в сессию под аккаунтом очереди.
pub fn line(account: Option<&Path>, project: &Path, session: &str) -> String {
    let env = match account {
        Some(dir) => format!("env CLAUDE_CONFIG_DIR={}", quote(dir)),
        None => under(None).join(" "),
    };
    format!("cd {} && {env} claude attach {session}", quote(project))
}

/// Команда, открывающая сессию вкладкой; `None` — этот терминал так не умеет. `var` читает
/// окружение экрана.
pub fn command(
    var: impl Fn(&str) -> Option<String>,
    account: Option<&Path>,
    project: &Path,
    session: &str,
) -> Option<Cmd> {
    let set = |name: &str| var(name).is_some_and(|v| !v.is_empty());
    // У новой вкладки своё окружение: аккаунт называется явно.
    let mut attach = under(account);
    attach.extend(["claude", "attach", session].map(String::from));
    let dir: PathBuf = project.to_owned();
    // Папку получает оболочка аргументом: `-c` у tmux раскрывает в пути `#{…}` и `#(…)`.
    let in_dir = |script: &str| {
        let mut argv: Vec<String> = ["sh", "-c", script].map(String::from).into();
        argv.push(dir.display().to_string());
        argv.extend(attach.iter().cloned());
        argv
    };
    let (program, args) = if set("TMUX") {
        let mut args: Vec<String> = ["new-window", "-n", session].map(String::from).into();
        args.extend(in_dir(r#"cd "$0" && exec "$@""#));
        ("tmux", args)
    } else if set("HC_TERMINAL_ID") || set("HC_TERMINAL_SOCKET") {
        // После выхода из сессии вкладка закрывается; не открылась — остаётся с ошибкой.
        let argv = in_dir(r#"cd "$0" && "$@" && exec hc kill "$HC_TERMINAL_ID""#);
        let tab = json!({"name": session, "argv": argv}).to_string();
        ("herdr-app", vec!["do".into(), "tab.new".into(), tab])
    } else {
        return None;
    };
    Some(Cmd { program: program.into(), args, only: None, env: vec![], dir, timeout: Duration::from_secs(10) })
}
