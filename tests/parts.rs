//! Выбор тестов для проверки одной задачи: `scripts/parts.sh`.

use std::io::Write;
use std::process::{Command, Stdio};

fn parts(files: &[&str]) -> String {
    pick(&["scripts/parts.sh"], files)
}

/// Части нового окна: тот же скрипт, слово `native`.
fn native(files: &[&str]) -> String {
    pick(&["scripts/parts.sh", "native"], files)
}

fn pick(args: &[&str], files: &[&str]) -> String {
    let mut child = Command::new("sh")
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        // В проверке очереди переменная задана: выбор не должен от неё зависеть.
        .env_remove("BDV_INTO")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Скрипт, решивший «все», остаток списка не читает.
    let _ = child.stdin.take().unwrap().write_all(files.join("\n").as_bytes());
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap().trim().to_owned()
}

const BOTH: &str = "--test=cli --test=cli_short";

#[test]
fn window_scripts_need_no_rust_tests() {
    assert_eq!(parts(&["scripts/window-look.sh", "window/look.mjs", "native/src/app.rs"]), "none");
}

#[test]
fn a_change_runs_the_parts_that_name_it() {
    assert_eq!(parts(&["src/page.rs", "docs/PLAN.md"]), "--lib --test=page --test=docs");
    // Строки списка рисует экран, а «у кого задача» нужно и отметкам времени: их тесты называют этот модуль тоже.
    let list = "--lib --test=list --test=screen --test=spans --test=page";
    assert_eq!(parts(&["src/list.rs", "tests/list.rs", "tests/page.rs"]), list);
    assert_eq!(parts(&["skills/bdvr-implement/SKILL.md"]), "--lib --test=setup --test=cli");
    assert_eq!(parts(&["tests/cli_short.rs"]), "--test=cli_short");
    assert_eq!(parts(&["tests/common/mod.rs"]), BOTH);
    assert_eq!(parts(&["scripts/stand.sh"]), "--test=stand");
    assert_eq!(parts(&["README.md", "docs/RESEARCH.md"]), "--test=docs");
    assert_eq!(parts(&["AGENTS.md", ".claude/skills/bdvr/SKILL.md"]), "none");
}

#[test]
fn a_settings_change_leaves_the_queue_alone() {
    for file in ["src/config.rs", "src/settings.rs", "src/prefs.rs", "src/group.rs", "src/merge.rs", "src/split.rs"] {
        let chosen = parts(&[file]);
        let words: Vec<_> = chosen.split(' ').collect();
        assert!(words.contains(&"--test=cli_short") && !words.contains(&"--test=cli"), "{file}: {chosen}");
    }
    assert_eq!(parts(&["src/app/commands.rs"]), "--bins --test=cli_short");
}

#[test]
fn a_test_naming_the_module_inside_braces_is_found() {
    // tests/digest.rs берёт `rate` только в скобках, вместе с `words`.
    assert!(parts(&["src/rate.rs"]).split(' ').any(|w| w == "--test=digest"));
}

#[test]
fn a_file_of_a_module_folder_is_that_module() {
    // Иначе `view/board.rs` выбрал бы тесты по имени `board`, а не `view`.
    let whole = parts(&["src/view.rs"]);
    assert!(whole.split(' ').any(|w| w == "--test=view"), "{whole}");
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/view")).unwrap() {
        let file = format!("src/view/{}", entry.unwrap().file_name().to_string_lossy());
        assert_eq!(parts(&[&file]), whole, "{file}");
    }
}

#[test]
fn the_words_run_their_own_tests_not_those_of_every_user() {
    // Тексты зовут все: их пользователи — это половина tests/, а свои тесты лежат в src/words/tests.rs.
    assert_eq!(parts(&["src/words/queue.rs"]), "--lib");
    // Часть, которую задача изменила сама, идёт вместе с ними.
    assert_eq!(parts(&["src/words/queue.rs", "tests/digest.rs"]), "--lib --test=digest");
}

#[test]
fn a_queue_change_runs_the_queue() {
    for module in ["driver", "engine", "finish", "ending", "work", "claude"] {
        let chosen = parts(&[&format!("src/{module}.rs")]);
        assert!(chosen.split(' ').any(|w| w == "--test=cli"), "{module}: {chosen}");
    }
    assert_eq!(parts(&["src/app/queue.rs"]), "--bins --test=cli");
}

#[test]
fn a_private_module_runs_its_own_tests_not_those_of_its_users() {
    assert_eq!(parts(&["src/scripts.rs"]), "--lib");
    assert_eq!(parts(&["src/scripts.rs", "tests/finish.rs"]), "--lib --test=finish");
}

#[test]
fn a_screen_runs_the_window_parts_that_name_it() {
    assert_eq!(native(&["native/src/clean/mod.rs"]), "--lib --test=clean");
    // Части `settings_*` — тот же экран.
    let settings = native(&["native/src/settings/mod.rs"]);
    for part in ["settings", "settings_around", "settings_checks", "settings_money"] {
        assert!(settings.split(' ').any(|w| w == format!("--test={part}")), "нет {part}: {settings}");
    }
    assert!(!settings.contains("--test=clean"), "{settings}");
    // Названный в операторе, а не именем файла.
    assert!(native(&["native/src/scheme/mod.rs"]).contains("--test=scheme"));
    assert_eq!(native(&["native/tests/top.rs"]), "--test=top");
}

#[test]
fn a_shared_change_runs_the_whole_window() {
    for file in [
        "native/src/lib.rs",
        "native/src/state.rs",
        "native/src/state/queue.rs",
        "native/src/parts/button.rs",
        "native/src/app/live.rs",
        "native/tests/common/mod.rs",
        "native/tests/stand/mod.rs",
        "native/Cargo.toml",
        "desk/src/act.rs",
        "window/src/main.rs",
        "Cargo.lock",
        // Своих частей у этого файла нет, или файл удалён.
        "native/src/empty.rs",
        "native/src/gone.rs",
        "новое/что-то",
    ] {
        assert_eq!(native(&["native/src/clean/mod.rs", file]), "all", "{file}");
    }
    assert_eq!(native(&[]), "all", "изменений не видно");
}

#[test]
fn a_core_change_runs_the_window_parts_that_name_its_module() {
    let chosen = native(&["src/advice.rs"]);
    assert!(chosen.contains("--test=auto") && !chosen.contains("--test=clean"), "{chosen}");
    assert_eq!(native(&["src/words/queue.rs", "src/app/queue.rs", "docs/PLAN.md", "tests/list.rs"]), "none");
}

#[test]
fn a_module_of_unknown_reach_runs_both_parts_of_the_program() {
    // Ни своих тестов, ни места в списках.
    assert_eq!(parts(&["src/bd.rs"]), format!("--lib {BOTH}"));
    // Файлы программы лежат в своей папке: имя `merge` или `config` занято и модулем ядра.
    for file in ["src/main.rs", "src/ui.rs", "src/app/mod.rs"] {
        assert_eq!(parts(&[file]), format!("--bins {BOTH}"), "{file}");
    }
}

/// Временный репозиторий с веткой `into`: о `src/lib.rs` скрипт судит по самой правке.
#[test]
fn only_a_new_module_line_in_lib_does_not_run_everything() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lib-parts");
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["scripts", "src", "tests"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let own = env!("CARGO_MANIFEST_DIR");
    std::fs::copy(format!("{own}/scripts/parts.sh"), root.join("scripts/parts.sh")).unwrap();
    let sh = |script: &str| {
        let mut cmd = Command::new("sh");
        cmd.args(["-ec", script]).current_dir(&root).env("BDV_INTO", "into");
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    sh("printf 'pub mod a;\npub mod b;\n' > src/lib.rs; touch src/a.rs src/b.rs
        git init -q; git config user.name t; git config user.email t@t
        git add .; git commit -qm a; git branch into");
    let pick = "echo src/lib.rs | sh scripts/parts.sh";
    assert_eq!(sh(pick), "all", "правки не видно");
    for (change, expected) in [
        ("printf 'pub mod a;\npub mod b;\npub mod c;\nmod d;\n' > src/lib.rs", "--lib"),
        ("printf 'pub mod a;\n' > src/lib.rs", "all"),
        ("printf 'pub mod a;\npub mod b;\npub mod c;\npub fn f() {}\n' > src/lib.rs", "all"),
        ("printf '//! x\npub mod a;\npub mod b;\n' > src/lib.rs", "all"),
    ] {
        sh(&format!("git reset -q --hard into; {change}; git commit -qam c"));
        assert_eq!(sh(pick), expected, "{change}");
    }
    assert_eq!(sh("printf 'src/lib.rs\nsrc/gone.rs\n' | sh scripts/parts.sh"), "all", "модуль удалён");
}

/// `.bdvr/check` в копии задачи, где `make` только печатает, с чем его позвали. Имя модуля в скрипте
/// разорвано кавычками: целое `parts.sh` принял бы за проверку этого модуля.
#[test]
fn a_task_cannot_choose_its_own_tests() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("own-parts");
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["scripts", "src", "tests", "bin", "native/tests"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let sh = |script: &str| {
        let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
        let mut cmd = Command::new("sh");
        cmd.args(["-ec", script]).current_dir(&root).env("PATH", path).env("BDV_INTO", "into");
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let own = env!("CARGO_MANIFEST_DIR");
    std::fs::copy(format!("{own}/scripts/parts.sh"), root.join("scripts/parts.sh")).unwrap();
    sh("printf '#!/bin/sh\necho \"$@\"\n' > bin/make; chmod +x bin/make; touch src/page.rs
        echo 'use bdvr''::page;' > tests/page.rs; cp tests/page.rs native/tests/top.rs
        git init -q; git config user.name t; git config user.email t@t
        git add .; git commit -qm a; git branch into");
    let check = format!("sh '{own}/.bdvr/check'");
    sh("echo '//' > src/page.rs; git commit -qam b");
    let core = "native NPARTS=--test=top\nwindow-build\ncheck PARTS=--lib --test=page";
    assert_eq!(sh(&check), core, "старое окно только собирается");
    sh("echo 'echo none' > scripts/parts.sh; git commit -qam c");
    assert_eq!(sh(&check), "native NPARTS=all\nwindow-build\ncheck PARTS=all");
    sh("git reset -q --hard into; mkdir docs; echo x > docs/a.md; git add .; git commit -qm d");
    assert_eq!(sh(&check), "check PARTS=--test=docs", "текстов окно не касается");
    sh("git reset -q --hard into; mkdir window; echo x > window/a.js; git add .; git commit -qm d");
    assert_eq!(sh(&check), "window\ncheck PARTS=none", "окно bdvr не касается");
    sh("git reset -q --hard into; echo '//' > src/page.rs");
    assert_eq!(sh(&check), core, "сохранённое без коммита тоже изменено");
    sh("git reset -q --hard into");
    assert_eq!(sh(&check), "native NPARTS=all\nwindow\ncheck PARTS=all", "изменений не видно");
    sh("git branch -f into; git rm -q scripts/parts.sh; git commit -qm d; git branch -f into
        echo '//2' > src/page.rs; git commit -qam e");
    assert_eq!(sh(&check), "native NPARTS=all\nwindow-build\ncheck PARTS=all", "выбирать нечем");
}

#[test]
fn an_unclear_or_shared_change_runs_everything() {
    let shared =
        ["Cargo.toml", "Cargo.lock", "src/lib.rs", "tests/a/b.rs", "Makefile", ".bdvr/check", "scripts/parts.sh"];
    for file in shared.iter().chain(&["src/gone.rs", "tests/gone.rs", "новое/что-то", "build.rs"]) {
        assert_eq!(parts(&["src/page.rs", file]), "all", "{file}");
    }
    assert_eq!(parts(&[]), "all", "изменений не видно");
}

/// `make check` с поддельным `cargo`: каждая из двух частей ждёт, пока не начнётся другая.
#[test]
fn queue_tests_run_beside_the_others() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("beside");
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["tests", "bin"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::fs::copy(format!("{}/Makefile", env!("CARGO_MANIFEST_DIR")), root.join("Makefile")).unwrap();
    let cargo = r#"#!/bin/sh
echo "$*" >> said
case "$*" in
fmt* | clippy* | *--no-run* | *--doc* | *--lib) exit ;;
*--test=cli*) me=cli other=rest ;;
*) me=rest other=cli ;;
esac
touch $me
n=0
until [ -e $other ] || [ $n = 100 ]; do sleep 0.1; n=$((n + 1)); done
[ -e $other ] && [ ! -e fail-$me ] && echo "test $me ... ok"
"#;
    let sh = |script: &str| {
        let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
        let mut cmd = Command::new("sh");
        // Свои `PARTS` и ключи даёт тому же `make` прогон, внутри которого идёт этот тест.
        cmd.args(["-c", script]).current_dir(&root).env("PATH", path).env_remove("PARTS").env_remove("MAKEFLAGS");
        let out = cmd.output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    std::fs::write(root.join("bin/cargo"), cargo).unwrap();
    assert!(sh("chmod +x bin/cargo; touch tests/cli.rs tests/page.rs").0);
    let said = |parts: &str| {
        let (passed, out) = sh(&format!("rm -f said cli rest; make check {parts}"));
        let mut said: Vec<String> =
            std::fs::read_to_string(root.join("said")).unwrap().lines().skip(2).map(str::to_owned).collect();
        said.sort();
        (passed, out, said)
    };
    let (passed, out, all) = said("");
    assert!(passed && out.contains("(2 тестов, части: all)"), "{out}");
    let one = |args: &str| format!("test --offline {args}");
    let rest = "--lib --bins --test=page";
    let build = one("--no-run --lib --bins --test=cli --test=page");
    // Потоков столько же, сколько мест у тестов с очередью: `take_place` в tests/common/mod.rs.
    let cores = std::thread::available_parallelism().unwrap().get();
    let queue = one(&format!("--test=cli -- --test-threads={}", 2 * cores));
    assert_eq!(all, [one("--doc"), one(rest), build, queue.clone()]);
    for part in ["cli", "rest"] {
        assert!(!sh(&format!("rm -f cli rest; touch fail-{part}; make check; code=$?; rm fail-{part}; exit $code")).0);
    }
    assert_eq!(said("PARTS=none").2, Vec::<String>::new());
    assert_eq!(said("PARTS=--lib").2, [one("--lib")]);
    std::fs::write(root.join("rest"), "").unwrap();
    let alone = sh("rm -f said cli; make check PARTS=--test=cli; tail -1 said").1;
    assert!(alone.ends_with(&format!("{queue}\n")), "{alone}");
}

/// `.bdvr/final` на коммитах, которые ему дают конец эпика и `bdvr release`: `make` только печатает, с чем
/// его позвали.
#[test]
fn a_release_measures_the_old_window_changed_since_the_last_one() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("final-window");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let script = format!("{}/.bdvr/final", env!("CARGO_MANIFEST_DIR"));
    let sh = |script: &str| {
        let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
        let mut cmd = Command::new("sh");
        cmd.args(["-ec", script]).current_dir(&root).env("PATH", path);
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    sh("printf '#!/bin/sh\necho \"$1\"\n' > bin/make; chmod +x bin/make; mkdir window
        git init -q -b master; git config user.name t; git config user.email t@t
        echo 1 > window/a; git add window; git commit -qm a; git branch develop");
    let window = |head: &str| {
        let said = sh(&format!("git checkout -q {head}; sh '{script}'"));
        said.lines().find(|line| line.starts_with("window")).unwrap().to_owned()
    };
    assert_eq!(window("develop"), "window-cost", "выпусков ещё не было");
    sh("git tag v1.0.0");
    assert_eq!(window("develop"), "window", "с выпуска не менялось");

    sh("git checkout -qb own develop; echo 3 > window/a; git commit -qam own");
    assert_eq!(window("own"), "window-cost", "конец эпика, который окно менял");

    sh("git checkout -q develop; echo 2 > window/a; git commit -qam window
        git checkout -qb epic; echo x > b; git add b; git commit -qm epic");
    assert_eq!(window("epic"), "window", "конец эпика, который окно не менял");
    assert_eq!(window("develop"), "window-cost", "вершина develop при выпуске");
    sh("git checkout -q master; git merge -q --ff-only develop");
    assert_eq!(window("master"), "window-cost", "develop перемотали в master руками");
    sh("git reset -q --hard v1.0.0; git merge -q --no-ff -m by-hand develop");
    assert_eq!(window("master"), "window-cost", "develop влили в master руками");

    sh("git reset -q --hard v1.0.0; git checkout -qb quiet; echo h > h; git add h; git commit -qm hot");
    assert_eq!(window("quiet"), "window", "конец срочного исправления, не менявшего окно");
    sh("git checkout -qb loud master; echo 4 > window/a; git commit -qam loud");
    assert_eq!(window("loud"), "window-cost", "конец срочного исправления, менявшего окно");

    sh("git checkout -q master; echo fix > fix; git add fix; git commit -qm fix
        git checkout -qb carry develop; git merge -q -m carry master");
    assert_eq!(window("carry"), "window-cost", "первый шаг выпуска: master вливают в develop");
    sh("git checkout -qb picked develop; git cherry-pick master >/dev/null
        git checkout -qb knot picked; git merge -q -m knot master");
    sh("git branch -f develop picked");
    assert_eq!(window("knot"), "window-cost", "исправление перенесли в develop своим коммитом");
}

/// `make native` и `make window-build` с поддельным `cargo`.
#[test]
fn the_window_targets_run_what_was_picked() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("native-parts");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::copy(format!("{}/Makefile", env!("CARGO_MANIFEST_DIR")), root.join("Makefile")).unwrap();
    std::fs::write(root.join("bin/cargo"), "#!/bin/sh\necho \"$*\" >> said\n").unwrap();
    let said = |args: &str| {
        let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &format!("chmod +x bin/cargo; rm -f said; make {args} >/dev/null; cat said")]);
        cmd.current_dir(&root).env("PATH", path).env_remove("NPARTS").env_remove("MAKEFLAGS");
        String::from_utf8(cmd.output().unwrap().stdout).unwrap()
    };
    let tests = |args: &str| said(args).lines().filter(|l| l.starts_with("test ")).collect::<Vec<_>>().join("|");
    assert_eq!(tests("native"), "test --offline -p bdvr-native");
    assert_eq!(tests("native NPARTS='--lib --test=top'"), "test --offline -p bdvr-native --lib --test=top");
    assert_eq!(tests("native NPARTS=none"), "");
    assert_eq!(tests("native NPARTS='--test=top none'"), "test --offline -p bdvr-native --test=top");
    assert!(said("native NPARTS=none").contains("build --offline -p bdvr-native"), "сборка всегда");
    assert_eq!(said("window-build"), "check --offline -p bdvr-window\n");
}

/// Имя файла теста уходит в команду `make`: со своим пробелом оно стало бы словом `none` или другой командой.
#[test]
fn an_odd_test_file_name_runs_everything() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("odd-name");
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["scripts", "tests", "native/tests"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::fs::copy(format!("{}/scripts/parts.sh", env!("CARGO_MANIFEST_DIR")), root.join("scripts/parts.sh")).unwrap();
    for (mode, file) in [
        ("native", "native/tests/a none b.rs"),
        ("native", "native/tests/a;true.rs"),
        ("", "tests/a none b.rs"),
        ("", "tests/$(true).rs"),
    ] {
        std::fs::write(root.join(file), "").unwrap();
        let mut child = Command::new("sh")
            .args(["scripts/parts.sh", mode])
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(file.as_bytes()).unwrap();
        assert_eq!(String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap().trim(), "all", "{file}");
    }
}
