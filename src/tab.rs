//! Сессия новой вкладкой терминала, в котором работает экран. Умеют tmux и Herdr, как в bdv
//! (`beads-viewer/internal/agent/tab.go`); здесь только команда, запускает её экран.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use crate::proc::Cmd;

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
    let mut attach = vec!["env".to_owned()];
    match account {
        Some(dir) => attach.push(format!("CLAUDE_CONFIG_DIR={}", dir.display())),
        None => attach.extend(["-u", "CLAUDE_CONFIG_DIR"].map(String::from)),
    }
    attach.extend(["claude", "attach", session].map(String::from));
    let dir: PathBuf = project.to_owned();
    let (program, args) = if set("TMUX") {
        let mut args: Vec<String> = ["new-window", "-n", session, "-c"].map(String::from).into();
        args.push(dir.display().to_string());
        args.extend(attach);
        ("tmux", args)
    } else if set("HC_TERMINAL_ID") || set("HC_TERMINAL_SOCKET") {
        // После выхода из сессии вкладка закрывается; не открылась — остаётся с ошибкой.
        let script = r#"cd "$0" && "$@" && exec hc kill "$HC_TERMINAL_ID""#;
        let mut argv: Vec<String> = ["sh", "-c", script].map(String::from).into();
        argv.push(dir.display().to_string());
        argv.extend(attach);
        let tab = json!({"name": session, "argv": argv}).to_string();
        ("herdr-app", vec!["do".into(), "tab.new".into(), tab])
    } else {
        return None;
    };
    Some(Cmd { program: program.into(), args, only: None, env: vec![], dir, timeout: Duration::from_secs(10) })
}
