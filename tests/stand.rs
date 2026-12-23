//! Учебный проект: `scripts/stand.sh` с поддельным `bd`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};

use bdvr::setup;

/// Поддельный `bd` пишет, где и с чем его позвали, а на `dolt stop` отвечает как велено.
const BD: &str = r#"#!/bin/sh
echo "$PWD|$*|${BEADS_DIR-}" >> "$CALLS"
case "$1" in
init) mkdir -p .beads ;;
create) echo '{"id":"live-1"}' ;;
dolt) echo "$SAID" >&2; exit "$CODE" ;;
esac
"#;

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bd = dir.path().join("bin/bd");
        fs::create_dir_all(bd.parent().unwrap()).unwrap();
        fs::write(&bd, BD).unwrap();
        fs::set_permissions(&bd, fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }

    fn at(&self, name: &str) -> PathBuf {
        // Временная папка macOS лежит за ссылкой, а скрипт называет настоящий путь.
        self.dir.path().canonicalize().unwrap().join(name)
    }

    /// Запускает скрипт в сессии задачи: `BEADS_DIR` указывает на настоящую базу.
    fn stand(&self, args: &[&str], answer: (i32, &str)) -> Output {
        let path = format!("{}:{}", self.at("bin").display(), std::env::var("PATH").unwrap());
        Command::new("sh")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/stand.sh"))
            .args(args)
            .current_dir(self.dir.path())
            .envs([("PATH", path.as_str()), ("BEADS_DIR", "/настоящая/база"), ("SAID", answer.1)])
            .env("CODE", answer.0.to_string())
            .env("CALLS", self.at("calls"))
            .output()
            .unwrap()
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.at("calls")).unwrap_or_default().lines().map(str::to_owned).collect()
    }
}

/// Процесс вместо сервера базы: его узнают по рабочей папке.
struct Server(Child);

impl Server {
    /// Работает в `home`, а номер его записан в стенде `stand`.
    fn start(home: &Path, stand: &Path) -> Self {
        let child = Command::new("sleep").arg("60").current_dir(home).spawn().unwrap();
        fs::write(stand.join(".beads/dolt-server.pid"), child.id().to_string()).unwrap();
        Self(child)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
}

#[test]
fn stop_ends_the_server_of_the_stand_it_made_and_keeps_the_folder() {
    let bench = Bench::new();
    let dir = bench.at("stand");
    let dir = dir.to_str().unwrap();
    let made = bench.stand(&[dir], (0, ""));
    assert!(made.status.success(), "{}", said(&made));
    let _server = Server::start(&Path::new(dir).join(".beads"), Path::new(dir));

    for (answer, code) in [
        ((0, "Dolt server stopped."), 0),
        // Успел выйти сам: убирать уже нечего, и это не ошибка.
        ((1, "Error: Dolt server is not running"), 0),
        ((1, "Error: permission denied"), 2),
    ] {
        let out = bench.stand(&["--stop", dir], answer);
        assert_eq!(out.status.code(), Some(code), "{answer:?}: {}", said(&out));
        assert_eq!(said(&out).contains(answer.1), code == 2, "причина отказа названа: {}", said(&out));
        assert_eq!(bench.calls().last().unwrap(), &format!("{dir}|dolt stop|"), "своя база, а не настоящая");
    }
    assert!(Path::new(dir).join("README.md").is_file(), "папку скрипт не удаляет");
}

#[test]
fn a_stand_has_the_skills_without_which_the_queue_does_not_start() {
    let bench = Bench::new();
    let stand = bench.at("stand");
    let made = bench.stand(&[stand.to_str().unwrap()], (0, ""));
    assert!(made.status.success(), "{}", said(&made));
    let wrong: Vec<String> = setup::flow_skills(&stand, &bench.at("account")).into_iter().map(|f| f.what).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn stop_does_not_trust_the_number_of_a_server_that_is_gone() {
    let bench = Bench::new();
    let stand = bench.at("stand");
    let dir = stand.to_str().unwrap();
    assert!(bench.stand(&[dir], (0, "")).status.success());
    let before = bench.calls().len();
    let stop = || {
        let out = bench.stand(&["--stop", dir], (0, "Dolt server stopped."));
        assert_eq!(out.status.code(), Some(0), "{}", said(&out));
        assert!(said(&out).contains("уже не работает"), "{}", said(&out));
        assert_eq!(bench.calls().len(), before, "`bd dolt stop` остановила бы чужой: {:?}", bench.calls());
    };
    stop();
    // После перезагрузки номер из файла достался серверу другого проекта.
    let _other = Server::start(&bench.at("bin"), &stand);
    stop();
}

#[test]
fn stop_does_not_touch_a_folder_that_is_not_a_stand() {
    let bench = Bench::new();
    let other = bench.at("other");
    fs::create_dir_all(other.join(".beads")).unwrap();
    fs::write(other.join("README.md"), "# Магазин\n").unwrap();
    let missing = bench.at("missing");
    for args in [vec!["--stop", other.to_str().unwrap()], vec!["--stop", missing.to_str().unwrap()], vec!["--stop"]] {
        let out = bench.stand(&args, (0, ""));
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", said(&out));
    }
    assert!(bench.calls().is_empty(), "{:?}", bench.calls());
}
