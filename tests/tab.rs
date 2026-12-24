//! Какой командой сессия открывается вкладкой и какой терминал этого не умеет.

use std::path::Path;

use bdvr::tab;

fn command(set: &[(&str, &str)], account: Option<&str>) -> Option<(String, Vec<String>)> {
    let var = |name: &str| set.iter().find(|s| s.0 == name).map(|s| s.1.to_owned());
    tab::command(var, account.map(Path::new), Path::new("/p"), "d85dcc7a").map(|c| (c.program, c.args))
}

#[test]
fn tmux_opens_a_window_with_the_account_of_the_queue() {
    let (program, args) = command(&[("TMUX", "/tmp/s,1,0")], None).unwrap();
    assert_eq!(program, "tmux");
    let want =
        r#"new-window -n d85dcc7a sh -c cd "$0" && exec "$@" /p env -u CLAUDE_CONFIG_DIR claude attach d85dcc7a"#;
    assert_eq!(args.join(" "), want);
    let (_, args) = command(&[("TMUX", "x")], Some("/a b")).unwrap();
    assert!(args.contains(&"CLAUDE_CONFIG_DIR=/a b".to_owned()) && !args.contains(&"-u".to_owned()), "{args:?}");
}

#[test]
fn herdr_opens_a_tab_in_the_project() {
    let (program, args) = command(&[("HC_TERMINAL_ID", "7")], None).unwrap();
    assert_eq!((program.as_str(), &args[..2]), ("herdr-app", &["do".to_owned(), "tab.new".to_owned()][..]));
    let tab: serde_json::Value = serde_json::from_str(&args[2]).unwrap();
    let argv: Vec<_> = tab["argv"].as_array().unwrap().iter().filter_map(|a| a.as_str()).collect();
    assert_eq!(argv[..2], ["sh", "-c"]);
    assert_eq!(argv[3..], ["/p", "env", "-u", "CLAUDE_CONFIG_DIR", "claude", "attach", "d85dcc7a"]);
}

#[test]
fn other_terminals_have_no_tabs() {
    assert_eq!(command(&[("TERM_PROGRAM", "Apple_Terminal")], None), None);
    assert_eq!(command(&[("TMUX", "")], None), None);
}

/// tmux раскрывает формат в `-c`: папка с `#(…)` в имени не должна туда попасть.
#[test]
fn a_project_path_is_never_read_as_a_tmux_format() {
    let var = |name: &str| (name == "TMUX").then(|| "x".to_owned());
    let cmd = tab::command(var, None, Path::new("/p#(id)#{pid}"), "d85dcc7a").unwrap();
    assert_eq!(cmd.args[3..5], ["sh", "-c"], "{:?}", cmd.args);
    assert_eq!(cmd.args[6], "/p#(id)#{pid}");
}

#[test]
fn the_copied_line_runs_as_it_is_with_spaces_and_quotes_in_the_paths() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    let project = dir.join("it's a \"shop\" $(x)");
    std::fs::create_dir(&project).unwrap();
    let bin = dir.join("claude");
    std::fs::write(&bin, "#!/bin/sh\npwd\necho \"${CLAUDE_CONFIG_DIR-unset}\"\necho \"$@\"\n").unwrap();
    std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let account = dir.join("o'ther account");
    for (account, seen) in [(Some(account.as_path()), account.display().to_string()), (None, "unset".into())] {
        let line = tab::line(account, &project, "d85dcc7a");
        let out = std::process::Command::new("sh")
            .args(["-c", &line])
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .env("CLAUDE_CONFIG_DIR", "/чужой")
            .output()
            .unwrap();
        let want = format!("{}\n{seen}\nattach d85dcc7a\n", project.display());
        assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{line}");
    }
}
