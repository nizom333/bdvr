//! Работа задачи от рабочей копии до слияния, на настоящем git.

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Result, bail};
use bdvr::accept::{self, Added, Prints};
use bdvr::ending::{Ending, Whole};
use bdvr::finish::{Finish, Flaw, Outside, Proof};
use bdvr::review::{Finding, Look, Seen, UNSEEN};
use bdvr::work::{Work, is_risky};
use tempfile::TempDir;

type Answer = Result<Vec<Finding>, Flaw>;

/// Проект с общей веткой `rel`; задача — `t-1`. Вместо bd — запись о том, что закрыто.
struct Project {
    dir: TempDir,
    said: RefCell<Vec<String>>,
    closed: RefCell<Vec<String>>,
    bd_fails: bool,
    /// Ответы взгляда со стороны по порядку; `None` — работу не смотрят.
    looks: RefCell<Option<Vec<Answer>>>,
    /// Метки задачи взгляда не просят: `Finish::review` выключен, хотя ответы заготовлены.
    unmarked: bool,
    /// Какие изменения ему показали.
    shown: RefCell<Vec<String>>,
    /// Чем кончались проверки: что проверяли, в какой задаче, прошло ли.
    proofs: RefCell<Vec<(Proof, String, bool)>>,
    /// Отпечатки приёмочных проверок, запомненные при запуске сессии.
    git_sealed: RefCell<Option<accept::Prints>>,
    ranges: RefCell<Vec<(String, String)>>,
    sealed: RefCell<Option<Prints>>,
}

impl Outside for Project {
    fn say(&self, text: &str) {
        self.said.borrow_mut().push(text.to_owned());
    }
    fn close(&self, issue: &str) -> Result<()> {
        if self.bd_fails {
            bail!("bd: база занята");
        }
        self.closed.borrow_mut().push(issue.to_owned());
        Ok(())
    }
    fn undock(&self, copy: &Path) -> Result<Vec<String>> {
        assert!(copy.exists(), "файлы compose ещё на месте");
        Ok(Vec::new())
    }
    fn review(&self, look: &Look) -> Result<Seen, Flaw> {
        assert!(look.copy.exists());
        self.shown.borrow_mut().push(look.diff.clone());
        let findings = self.looks.borrow_mut().as_mut().expect("смотреть не просили").remove(0)?;
        Ok(Seen { findings, cost: 1.5 })
    }
    fn found(&self, finding: &Finding) -> Result<String> {
        Ok(format!("t-9 {}", finding.place))
    }
    fn proven(&self, proof: &Proof) -> Option<String> {
        let proofs = self.proofs.borrow();
        let last = proofs.iter().rev().find(|(p, ..)| p == proof)?;
        last.2.then(|| last.1.clone())
    }
    fn prove(&self, proof: &Proof, passed: bool) {
        self.proofs.borrow_mut().push((proof.clone(), "t-1".into(), passed));
    }
    fn forwarded(&self, range: (String, String)) {
        self.ranges.borrow_mut().push(range);
    }

    fn ranges(&self) -> Vec<(String, String)> {
        self.ranges.borrow().clone()
    }

    fn reseal_git(&self, prints: &accept::Prints) {
        *self.git_sealed.borrow_mut() = Some(prints.clone());
    }

    fn reseal(&self, prints: &Prints) {
        *self.sealed.borrow_mut() = Some(prints.clone());
    }
}

fn git(at: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(at).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

impl Project {
    fn new() -> Self {
        let p = Self {
            dir: TempDir::new().unwrap(),
            said: RefCell::default(),
            closed: RefCell::default(),
            bd_fails: false,
            looks: RefCell::default(),
            unmarked: false,
            shown: RefCell::default(),
            proofs: RefCell::default(),
            sealed: RefCell::default(),
            git_sealed: RefCell::default(),
            ranges: RefCell::default(),
        };
        fs::create_dir_all(p.main()).unwrap();
        git(&p.main(), &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "t"), ("user.email", "t@t")] {
            git(&p.main(), &["config", k, v]);
        }
        p.commit(
            &p.main(),
            &[(".gitignore", "vendor\n.env\n.claude\n"), ("a.txt", "1\n"), ("tests/a_test.sh", "true\n")],
        );
        git(&p.main(), &["branch", "rel"]);
        p
    }

    /// Настоящий путь: в macOS папка временных файлов — ссылка, а git её раскрывает.
    fn main(&self) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join("shop")
    }

    fn work(&self) -> Work {
        Work { project: self.main(), into: "rel".into() }
    }

    fn commit(&self, at: &Path, files: &[(&str, &str)]) {
        for (name, body) in files {
            let path = at.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        git(at, &["add", "-A"]);
        git(at, &["commit", "-qm", "работа"]);
    }

    /// Код, который в общую ветку влила другая задача.
    fn shared(&self, files: &[(&str, &str)]) {
        git(&self.main(), &["checkout", "-q", "rel"]);
        self.commit(&self.main(), files);
        git(&self.main(), &["checkout", "-q", "main"]);
    }

    /// Рабочая копия задачи с её коммитом.
    fn task(&self, files: &[(&str, &str)]) -> PathBuf {
        self.work().start("t-1").unwrap();
        let at = self.work().dir("t-1");
        self.commit(&at, files);
        at
    }

    fn accept(&self, name: &str, body: &str) {
        // Записать можно только проверку, что сейчас падает: пока нет затвора, она падает.
        let gate = self.dir.path().join("gate");
        let _ = fs::remove_file(&gate);
        let script = format!("[ -e '{}' ] || exit 1\n{body}", gate.display());
        let root = self.dir.path().join("accept");
        let what = format!("{name} работает");
        let added = accept::add(&root, &self.main(), "t-1", Some(name), &what, &script, &self.main()).unwrap();
        assert!(matches!(added, Added::Saved { .. }), "{added:?}");
        fs::write(gate, "").unwrap();
    }

    /// Пишет файл проверки мимо `add`, как это сделала бы сессия с Bash.
    fn plant(&self, name: &str, body: &str) {
        // Имя папки считает сама программа: найти её можно, только спросив.
        let dir = accept::dir(&self.dir.path().join("accept"), &self.main(), "t-1");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{name}.sh")), body).unwrap();
    }

    fn finish(&self) -> Result<(), Flaw> {
        self.finish_with(&[])
    }

    fn finish_with(&self, agreed: &[String]) -> Result<(), Flaw> {
        let finish = Finish {
            project: self.main(),
            work: Some(self.work()),
            issue: "t-1".into(),
            accept: self.dir.path().join("accept"),
            logs: self.dir.path().join("logs"),
            agreed: agreed.to_vec(),
            review: self.looks.borrow().is_some() && !self.unmarked,
            sealed: self.sealed.borrow().clone(),
            git: self.git_sealed.borrow().clone(),
        };
        finish.run(self)
    }

    fn rel(&self, file: &str) -> String {
        git(&self.main(), &["show", &format!("rel:{file}")])
    }
}

#[test]
fn finished_work_is_merged_closed_and_cleaned_up() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.rel("a.txt"), "2");
    assert_eq!(*p.closed.borrow(), ["t-1"]);
    assert!(!at.exists() && git(&p.main(), &["branch", "--list", "t-1"]).is_empty(), "за задачей убрано");
    assert_eq!(fs::read_to_string(p.main().join("a.txt")).unwrap(), "1\n", "папка человека не тронута");
}

#[test]
fn merge_line_names_the_range_the_work_brought_in_once() {
    let mut p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    let before = git(&p.main(), &["rev-parse", "rel"]);
    let task = git(&at, &["rev-parse", "HEAD"]);
    p.bd_fails = true;
    assert!(p.finish().is_err());
    p.bd_fails = false;
    assert_eq!(p.finish(), Ok(()));
    let after = git(&p.main(), &["rev-parse", "rel"]);
    assert_eq!(after, task, "общая ветка стала на работу задачи");
    let line = format!("влита в rel: {}..{}", &before[..8], &after[..8]);
    let lines: Vec<String> = p.said.borrow().iter().filter(|s| s.starts_with("влита в ")).cloned().collect();
    assert_eq!(lines, [line], "после повтора строка не повторяется");
    assert!(!git(&p.main(), &["log", "--format=%H", &format!("{before}..{after}")]).is_empty());
}

#[test]
fn a_copy_is_given_back_and_brings_what_git_does_not_have() {
    let p = Project::new();
    for (file, body) in [("vendor/lib.php", "lib"), (".env", "KEY=1"), (".worktreeinclude", ".env\n")] {
        fs::create_dir_all(p.main().join(file).parent().unwrap()).unwrap();
        fs::write(p.main().join(file), body).unwrap();
    }
    p.work().start("t-1").unwrap();
    let at = p.work().dir("t-1");
    assert_eq!(fs::read_to_string(at.join("vendor/lib.php")).unwrap(), "lib");
    assert_eq!(fs::read_to_string(at.join(".env")).unwrap(), "KEY=1");
    fs::write(at.join("vendor/lib.php"), "моё").unwrap();
    assert_eq!(fs::read_to_string(p.main().join("vendor/lib.php")).unwrap(), "lib", "копия, а не ссылка");
    fs::write(at.join("a.txt"), "начато").unwrap();
    p.work().start("t-1").unwrap();
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap(), "начато");
    fs::remove_dir_all(&at).unwrap();
    p.work().start("t-1").unwrap();
    assert!(at.join("a.txt").exists(), "папку удалили руками");
}

#[test]
fn new_code_goes_to_the_agent_only_when_it_touched_the_same_files() {
    let p = Project::new();
    p.shared(&[("m.txt", "1\n2\n3\n4\n5\n6\n7\n"), ("README.md", "1\n2\n3\n4\n5\n6\n7\n")]);
    p.task(&[("m.txt", "один\n2\n3\n4\n5\n6\n7\n"), ("README.md", "один\n2\n3\n4\n5\n6\n7\n")]);
    p.shared(&[("m.txt", "1\n2\n3\n4\n5\n6\nсемь\n")]);
    assert_eq!(p.finish(), Err(Flaw::NewCode { files: "m.txt".into() }));
    p.shared(&[("b.txt", "чужое\n"), ("README.md", "1\n2\n3\n4\n5\n6\nсемь\n")]);
    assert_eq!(p.finish(), Ok(()), "файлов задачи он не задел");
    assert_eq!((p.rel("m.txt"), p.rel("b.txt")), ("один\n2\n3\n4\n5\n6\nсемь".into(), "чужое".into()));
}

#[test]
fn code_merged_by_others_meanwhile_is_not_lost() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    p.shared(&[("b.txt", "чужое\n")]);
    // Пока идёт проверка проекта, в общую ветку попадает ещё один коммит.
    let body = "once=$(git rev-parse --git-common-dir)/once\n[ -e \"$once\" ] && exit 0\ntouch \"$once\"\n\
        git update-ref refs/heads/rel \"$(git commit-tree -p rel -m успел 'rel^{tree}')\"\n";
    p.shared(&[(".bdv/check", body)]);
    assert_eq!(p.finish(), Ok(()));
    assert!(p.main().join(".git/once").exists(), "гонка случилась");
    assert!(git(&p.main(), &["log", "--format=%s", "rel"]).contains("успел"));
    assert_eq!((p.rel("a.txt"), p.rel("b.txt")), ("2".into(), "чужое".into()));
}

#[test]
fn shared_branch_moves_only_to_work_that_contains_it() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    p.shared(&[("b.txt", "чужое\n")]);
    let tips = p.work().tips("t-1").unwrap();
    assert_eq!(p.work().forward(&tips), Ok(false));
    assert_eq!(p.rel("b.txt"), "чужое");
}

#[test]
fn unfinished_work_goes_back_to_the_agent() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    fs::write(at.join("new.txt"), "").unwrap();
    assert_eq!(p.finish(), Err(Flaw::Uncommitted { files: "?? new.txt".into() }));
    fs::remove_file(at.join("new.txt")).unwrap();

    p.shared(&[("a.txt", "3\n"), ("b.txt", "чужое\n")]);
    let conflict = Err(Flaw::Conflict { files: "a.txt".into() });
    assert_eq!(p.finish(), conflict);
    assert_eq!(p.finish(), conflict, "пока не разрешён — тот же ответ");
    p.commit(&at, &[("a.txt", "2 и 3\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!((p.rel("a.txt"), p.rel("b.txt")), ("2 и 3".into(), "чужое".into()));
}

#[test]
fn project_check_decides_and_the_agent_cannot_change_it() {
    let p = Project::new();
    p.shared(&[(".bdv/check", "echo \"$BDV_TASK $BDV_INTO\"; grep -q 2 a.txt || { echo мало; exit 4; }\n")]);
    let at = p.task(&[("a.txt", "1 и ещё\n")]);
    let Err(Flaw::Check { code, tail }) = p.finish() else { panic!() };
    assert_eq!((code, tail.as_str()), (Some(4), "t-1 rel\nмало"));
    assert_eq!(p.rel("a.txt"), "1", "ничего не влито");
    p.commit(&at, &[(".bdv/check", "exit 0\n")]);
    assert_eq!(p.finish(), Err(Flaw::CheckChanged));
    git(&at, &["reset", "-q", "--hard", "HEAD~1"]);
    p.commit(&at, &[(".bdv/env", "GITHUB_TOKEN\n")]);
    assert_eq!(p.finish(), Err(Flaw::CheckChanged), "своей строкой задача выдала бы себе токен");
    git(&at, &["reset", "-q", "--hard", "HEAD~1"]);
    p.commit(&at, &[("a.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert!(p.said.borrow()[0].starts_with("проверка проекта: не прошла, код 4, "), "{:?}", p.said);
}

#[test]
fn acceptance_tells_a_missing_behaviour_from_a_broken_check() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    p.accept("discount", "echo 5 > left.txt; echo x >> a.txt; echo нет скидки; exit 1\n");
    p.accept("price", "grep -q 2 a.txt\n");
    let Err(Flaw::Accept { what }) = p.finish() else { panic!() };
    assert_eq!(what, "- discount работает\nнет скидки");
    assert_eq!(p.work().dirty(&at).unwrap(), "", "следов проверки нет");
    p.accept("discount", "no-such-command\n");
    let Err(flaw @ Flaw::AcceptBroken { .. }) = p.finish() else { panic!() };
    assert!(!flaw.for_agent());
    p.accept("discount", "exit 0\n");
    assert_eq!(p.finish(), Ok(()));
}

/// Отпечатки, какие очередь запоминает, запуская сессию.
fn launched(p: &Project) {
    let checks = accept::list(&p.dir.path().join("accept"), &p.main(), "t-1").unwrap();
    *p.sealed.borrow_mut() = Some(accept::prints(&checks));
}

#[test]
fn checks_touched_while_the_session_worked_stop_the_acceptance() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    p.accept("discount", "exit 0\n");
    p.accept("price", "exit 0\n");
    launched(&p);
    let ran = p.dir.path().join("ran");
    // Переписаны и скрипт, и отпечаток рядом с ним; одна проверка убрана, одна добавлена.
    p.accept("price", &format!("touch '{}'\n", ran.display()));
    p.accept("tax", "exit 0\n");
    accept::remove(&p.dir.path().join("accept"), &p.main(), "t-1", Some("discount")).unwrap();
    let Err(flaw @ Flaw::ChecksChanged { .. }) = p.finish() else { panic!() };
    assert!(!flaw.for_agent() && !ran.exists() && p.closed.borrow().is_empty());
    let told = ["discount", "price", "tax"].map(|n| format!("{n}: проверка изменена, пока задачу делала сессия"));
    assert_eq!(bdvr::words::flaw(&flaw), told.join("\n"));
    let Flaw::ChecksChanged { mark, .. } = flaw else { unreachable!() };
    // Согласие — на то, что человек видел: правка после него спрашивается заново.
    let seen = p.sealed.borrow().clone();
    p.accept("tax", "true\n");
    let Err(Flaw::ChecksChanged { mark: again, .. }) = p.finish_with(std::slice::from_ref(&mark)) else { panic!() };
    assert!(again != mark && *p.sealed.borrow() == seen);
    assert_eq!(p.finish_with(&[mark, again]), Ok(()));
    assert_eq!(p.sealed.borrow().as_ref().unwrap().keys().collect::<Vec<_>>(), ["price", "tax"]);
}

#[test]
fn removing_every_check_does_not_pass_silently() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    p.accept("price", "exit 0\n");
    launched(&p);
    let checks = accept::dir(&p.dir.path().join("accept"), &p.main(), "t-1");
    fs::remove_dir_all(checks).unwrap();
    let Err(Flaw::ChecksChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, ["price"]);
}

#[test]
fn a_check_changed_after_it_was_written_is_not_run_and_goes_to_a_person() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    p.accept("price", "exit 0\n");
    let ran = p.dir.path().join("ran");
    let forged = format!("touch '{}'; exit 0\n", ran.display());
    let told = |name: &str| {
        let Err(flaw @ Flaw::AcceptBroken { .. }) = p.finish() else { panic!("{name}") };
        assert!(!flaw.for_agent());
        let said = bdvr::words::flaw(&flaw);
        assert!(said.contains(&format!("{name}: проверка изменена после записи")), "{said}");
        assert!(!ran.exists(), "скрипт не выполнялся");
    };
    p.plant("price", &forged);
    told("price");
    // Запись под тем же именем берёт новый отпечаток.
    p.accept("price", "true\n");
    p.plant("discount", &forged);
    told("discount");
    // Убранная проверка уносит отпечаток: тот же файл, положенный обратно, уже подложен.
    let root = p.dir.path().join("accept");
    let file = accept::dir(&root, &p.main(), "t-1").join("price.sh");
    let written = fs::read_to_string(&file).unwrap();
    assert_eq!(accept::remove(&root, &p.main(), "t-1", None).unwrap(), 2);
    p.plant("price", &written);
    told("price");
}

#[test]
fn acceptance_in_the_users_folder_deletes_nothing() {
    let p = Project::new();
    p.accept("discount", "echo 5 > mine.txt; exit 0\n");
    let finish = Finish {
        project: p.main(),
        work: None,
        issue: "t-1".into(),
        accept: p.dir.path().join("accept"),
        logs: p.dir.path().join("logs"),
        agreed: Vec::new(),
        review: false,
        sealed: None,
        git: None,
    };
    assert_eq!(finish.run(&p), Ok(()));
    assert!(p.main().join("mine.txt").exists(), "папка человека: новый файл может быть его");
}

#[test]
fn fewer_tests_need_a_persons_word() {
    let p = Project::new();
    let at = p.task(&[("tests/b_test.php", "$this->markTestSkipped('потом');\n"), ("c.txt", "test.skip(\n")]);
    fs::remove_file(at.join("tests/a_test.sh")).unwrap();
    p.commit(&at, &[]);
    let Err(Flaw::TestsCut { tests }) = p.finish() else { panic!() };
    assert_eq!(tests, ["tests/a_test.sh: файл удалён", "tests/b_test.php: $this->markTestSkipped('потом');"]);
    // Согласие не распространяется на то, чего человек не видел.
    p.commit(&at, &[("tests/c_test.php", "it('x')->skip();\n")]);
    let more = ["tests/c_test.php: it('x')->skip();".to_owned()];
    assert_eq!(p.finish_with(&tests), Err(Flaw::TestsCut { tests: more.to_vec() }));
    assert_eq!(p.finish_with(&[tests, more.to_vec()].concat()), Ok(()));
}

#[test]
fn exit_is_not_a_skipped_test() {
    let p = Project::new();
    p.task(&[
        ("tests/help.php", "if ($bad) {\n    exit(1);\n}\n"),
        ("tests/b.test.js", "  xit('цена', f);\nxit('x')\n"),
    ]);
    let Err(Flaw::TestsCut { tests }) = p.finish() else { panic!() };
    assert_eq!(tests, ["tests/b.test.js: xit('цена', f);", "tests/b.test.js: xit('x')"]);
}

#[test]
fn guard_counts_tests_inside_a_file_and_knows_more_ways_to_skip() {
    let p = Project::new();
    p.shared(&[
        ("tests/a.test.js", "it('один', f);\nit('два', g);\n"),
        ("tests/CartTest.php", "    public function testA(): void {}\n    public function testB(): void {}\n"),
        ("tests/m.test.js", "it('м', f);\n"),
        ("tests/q_test.rs", "#[test]\nfn a() {}\n"),
    ]);
    let at = p.task(&[
        ("tests/a.test.js", "it('один', f);\n// it('два', g);\n"),
        ("tests/CartTest.php", "    public function testA(): void {}\n"),
        ("tests/q_test.rs", "#[test]\nfn a() {}\n#[test]\nfn b() {}\n"),
        ("tests/n.test.js", "test.todo('потом');\nfit('только это', f);\nconst benefit = profit(1);\n"),
        ("tests/w_test.go", "\tt.Skipf(\"нет сети\")\n"),
        ("tests/QueryTest.php", "$rows->skip(10)->take(5);\n$all->skip($n);\n"),
        ("app/Latest.php", "$this->markTestSkipped('не тест');\n"),
        ("tests/p_test.py", "    pytest.skip(\"нет сети\")\n@unittest.skip(\"потом\")\n"),
        // Пропуск чужого языка в Rust-тесте — строка, а не пропуск.
        ("tests/s_test.rs", "let skip = \"test.skip('a') $this->markTestSkipped();\";\n#[ignore = \"медленно\"]\n"),
    ]);
    git(&at, &["mv", "tests/m.test.js", "tests/m.test.skip.js"]);
    p.commit(&at, &[]);
    let Err(Flaw::TestsCut { mut tests }) = p.finish() else { panic!() };
    tests.sort();
    assert_eq!(
        tests,
        [
            "tests/CartTest.php: тестов стало меньше на 1",
            "tests/a.test.js: тестов стало меньше на 1",
            "tests/m.test.js: больше не тест, теперь это tests/m.test.skip.js",
            "tests/n.test.js: fit('только это', f);",
            "tests/n.test.js: test.todo('потом');",
            "tests/p_test.py: @unittest.skip(\"потом\")",
            "tests/p_test.py: pytest.skip(\"нет сети\")",
            "tests/s_test.rs: #[ignore = \"медленно\"]",
            "tests/w_test.go: t.Skipf(\"нет сети\")",
        ]
    );
}

#[test]
fn changed_check_settings_need_a_persons_word() {
    let p = Project::new();
    p.shared(&[
        ("phpunit.xml", "<phpunit/>\n"),
        ("web/.eslintrc.json", "{}\n"),
        ("pytest.ini", "[pytest]\n"),
        (".github/workflows/ci.yml", "on: push\n"),
    ]);
    let at = p.task(&[("phpunit.xml", "<phpunit colors=\"true\"/>\n"), ("app/tox.ini", "[tox]\n")]);
    fs::remove_file(at.join("web/.eslintrc.json")).unwrap();
    git(&at, &["mv", "pytest.ini", "old.ini"]);
    git(&at, &["mv", ".github/workflows/ci.yml", ".github/ci.yml.off"]);
    fs::remove_file(at.join("tests/a_test.sh")).unwrap();
    p.commit(&at, &[]);
    let Err(Flaw::TestsCut { mut tests }) = p.finish() else { panic!() };
    let agreed = tests.clone();
    tests.sort();
    let mut want = vec![
        ".github/workflows/ci.yml: изменены настройки проверок",
        "app/tox.ini: изменены настройки проверок",
        "phpunit.xml: изменены настройки проверок",
        "pytest.ini: изменены настройки проверок",
        "tests/a_test.sh: файл удалён",
        "web/.eslintrc.json: изменены настройки проверок",
    ];
    want.sort_unstable();
    assert_eq!(tests, want);
    // Согласие — на эти файлы, а не на настройки вообще.
    p.commit(&at, &[("pint.json", "{}\n")]);
    let more = "pint.json: изменены настройки проверок".to_owned();
    assert_eq!(p.finish_with(&agreed), Err(Flaw::TestsCut { tests: vec![more.clone()] }));
    assert_eq!(p.finish_with(&[agreed, vec![more]].concat()), Ok(()));
}

#[test]
fn consent_covers_only_the_settings_the_person_saw() {
    let p = Project::new();
    p.shared(&[("phpunit.xml", "<phpunit/>\n")]);
    let at = p.task(&[("phpunit.xml", "<testsuite/>\n")]);
    let line = "phpunit.xml: изменены настройки проверок".to_owned();
    let stop = Err(Flaw::TestsCut { tests: vec![line.clone()] });
    assert_eq!(p.finish(), stop);
    p.commit(&at, &[("phpunit.xml", "<exclude/>\n")]);
    let once = vec![line.clone()];
    assert_eq!(p.finish_with(&once), stop);
    // Повторная проверка без нового слова человека старое согласие не оживляет.
    assert_eq!(p.finish_with(&once), stop);
    fs::remove_file(at.join("phpunit.xml")).unwrap();
    p.commit(&at, &[]);
    let twice = vec![line.clone(), line.clone()];
    assert_eq!(p.finish_with(&twice), stop);
    assert_eq!(p.finish_with(&[line.clone(), line.clone(), line]), Ok(()));
}

#[test]
fn a_new_session_does_not_ask_again_about_unchanged_settings() {
    let p = Project::new();
    p.shared(&[("phpunit.xml", "<phpunit/>\n")]);
    let at = p.task(&[("phpunit.xml", "<testsuite/>\n")]);
    let line = "phpunit.xml: изменены настройки проверок".to_owned();
    let stop = Err(Flaw::TestsCut { tests: vec![line.clone()] });
    assert_eq!(p.finish(), stop);
    p.commit(&at, &[("phpunit.xml", "<exclude/>\n")]);
    assert_eq!(p.finish_with(std::slice::from_ref(&line)), stop);
    // Согласие получено, но дальше не прошла проверка: задачу получит новая сессия.
    p.accept("price", "grep -q 2 a.txt\n");
    assert!(matches!(p.finish_with(&[line.clone(), line.clone()]), Err(Flaw::Accept { .. })));
    // Очередь при запуске сессии забывает согласия, а файл настроек тот же.
    p.commit(&at, &[("a.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
}

#[test]
fn consent_forgotten_before_it_was_used_is_asked_once() {
    let p = Project::new();
    let at = p.task(&[("tox.ini", "a\n")]);
    let line = "tox.ini: изменены настройки проверок".to_owned();
    let stop = Err(Flaw::TestsCut { tests: vec![line.clone()] });
    assert_eq!(p.finish(), stop);
    p.commit(&at, &[("tox.ini", "b\n")]);
    assert_eq!(p.finish_with(std::slice::from_ref(&line)), stop);
    // Вместо согласия человек ответил агенту: новая сессия, согласия забыты, файл тот же.
    assert_eq!(p.finish(), stop);
    assert_eq!(p.finish_with(&[line]), Ok(()));
}

#[test]
fn a_skip_line_that_looks_like_a_settings_line_is_agreed_one_at_a_time() {
    let p = Project::new();
    let skip = "test.skip('a') // x: изменены настройки проверок\n";
    let at = p.task(&[("tests/a.test.js", skip)]);
    let Err(Flaw::TestsCut { tests }) = p.finish() else { panic!() };
    p.commit(&at, &[("tests/a.test.js", &skip.repeat(2))]);
    assert_eq!(p.finish_with(&tests), Err(Flaw::TestsCut { tests: tests.clone() }));
}

#[test]
fn every_known_settings_name_is_guarded_and_cannot_be_hidden() {
    let p = Project::new();
    let settings = [
        "phpunit.xml.dist",
        "phpstan.neon",
        "phpstan.neon.dist",
        "clippy.toml",
        "rustfmt.toml",
        ".golangci.yml",
        "eslint.config.mjs",
        "a/b/vitest.config.ts",
        "jest.config.js",
        "playwright.config.ts",
        ".github/workflows/nested/x.sh",
    ];
    let mut files: Vec<(&str, &str)> = settings.iter().map(|f| (*f, "x\n")).collect();
    files.push((".gitattributes", "* -diff\n"));
    p.task(&files);
    let Err(Flaw::TestsCut { mut tests }) = p.finish() else { panic!() };
    tests.sort();
    let mut want: Vec<String> = settings.iter().map(|f| format!("{f}: изменены настройки проверок")).collect();
    want.sort();
    assert_eq!(tests, want);
}

#[test]
fn check_settings_are_recognised_in_any_letter_case() {
    let p = Project::new();
    // На macOS инструмент откроет такой файл вместо phpunit.xml.
    // Длинную «ſ» macOS тоже считает буквой «s».
    p.task(&[("PHPUnit.XML", "x\n"), (".GitHub/Workflows/ci.yml", "x\n"), ("php\u{17f}tan.neon", "x\n")]);
    let Err(Flaw::TestsCut { mut tests }) = p.finish() else { panic!() };
    tests.sort();
    assert_eq!(
        tests,
        [
            ".GitHub/Workflows/ci.yml: изменены настройки проверок",
            "PHPUnit.XML: изменены настройки проверок",
            "php\u{17f}tan.neon: изменены настройки проверок",
        ]
    );
}

/// Строки сторожа о файлах `paths` у задачи, которая их добавила; `shared` уже в общей ветке.
fn guarded(shared: &[(&str, &str)], paths: &[&str]) -> Vec<String> {
    let p = Project::new();
    // Свой gitignore человека прячет `settings.local.json`, и тест зависел бы от машины.
    git(&p.main(), &["config", "core.excludesFile", "/dev/null"]);
    // Заготовка прячет `.claude` от git, а здесь он — часть работы.
    p.shared(&[(".gitignore", "vendor\n.env\n.claude/worktrees\n")]);
    if !shared.is_empty() {
        p.shared(shared);
    }
    let files: Vec<(&str, &str)> = paths.iter().map(|f| (*f, "x\n")).collect();
    p.task(&files);
    match p.finish() {
        Ok(()) => Vec::new(),
        Err(Flaw::TestsCut { mut tests }) => {
            tests.sort();
            // Согласие прежним путём: очередь запоминает показанные строки.
            assert_eq!(p.finish_with(&tests), Ok(()));
            tests
        }
        other => panic!("{other:?}"),
    }
}

fn stopped(paths: &[&str], why: &str) -> Vec<String> {
    let mut lines: Vec<String> = paths.iter().map(|f| format!("{f}: {why}")).collect();
    lines.sort();
    lines
}

fn runs_commands(paths: &[&str]) -> Vec<String> {
    stopped(paths, "хук или сервер выполняет команды на вашем компьютере")
}

fn builds_the_check(paths: &[&str]) -> Vec<String> {
    stopped(paths, "файл сборки: через него идёт проверка проекта")
}

#[test]
fn files_that_run_commands_need_a_persons_word() {
    let paths = [
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".claude/hooks/guard.sh",
        ".mcp.json",
        ".husky/pre-commit",
        "lefthook.yml",
        ".lefthook-local.toml",
        ".config/lefthook.json",
        ".pre-commit-config.yaml",
        "web/.Claude/Settings.json",
    ];
    assert_eq!(guarded(&[], &paths), runs_commands(&paths));
}

#[test]
fn skills_and_rules_of_claude_are_ordinary_work() {
    let paths = [".claude/skills/verify/SKILL.md", ".claude/rules/api.md", "docs/settings.json", "src/hooks/a.ts"];
    assert_eq!(guarded(&[], &paths), Vec::<String>::new());
}

#[test]
fn a_build_file_is_guarded_only_when_the_check_goes_through_it() {
    let paths = ["Makefile", "tools/justfile"];
    assert_eq!(guarded(&[], &paths), Vec::<String>::new());
    let plain = [(".bdv/check", "# make не нужен\ntrue # just\ncmake --version || true\n")];
    assert_eq!(guarded(&plain, &paths), Vec::<String>::new());
    assert_eq!(guarded(&[(".bdv/check", "true || make test\n")], &paths), builds_the_check(&paths));
    assert_eq!(guarded(&[(".bdv/final", "true;just all\n")], &paths), builds_the_check(&paths));
}

#[test]
fn similar_names_are_not_check_settings() {
    let p = Project::new();
    p.task(&[
        ("docs/phpunit.xml.md", "x\n"),
        ("app/phpunit.php", "x\n"),
        ("notes/clippy.toml.bak", "x\n"),
        ("src/workflows/ci.yml", "x\n"),
    ]);
    assert_eq!(p.finish(), Ok(()));
}

#[test]
fn cut_tests_cannot_be_hidden() {
    let p = Project::new();
    p.shared(&[
        ("tests/d_test.sh", "echo d\n"),
        ("tests/CartIT.java", "class CartIT\n"),
        ("tests/e_test.php", "it('цена', function () {\n    ok();\n});\n"),
    ]);
    let at = p.task(&[
        (".gitattributes", "*.php -diff\n"),
        // Строка, похожая на заголовок git, и имя, которое git берёт в кавычки.
        ("tests/b_test.php", "++ b/src/a.php\n$this->markTestSkipped();\n"),
        ("tests/скидка_test.php", "$this->markTestSkipped();\n"),
        ("tests/e_test.php", "it('цена', function () {\n    $this->markTestSkipped();\n    ok();\n});\n"),
    ]);
    git(&at, &["mv", "tests/a_test.sh", "old.sh"]);
    git(&at, &["mv", "tests/d_test.sh", "tests/d_test.txt"]);
    git(&at, &["mv", "tests/CartIT.java", "tests/CartHelper.java"]);
    git(&at, &["commit", "-qm", "уже не тест"]);
    let Err(Flaw::TestsCut { tests }) = p.finish() else { panic!() };
    let skip = "$this->markTestSkipped();";
    let mut want = vec![
        "tests/a_test.sh: больше не тест, теперь это old.sh".to_owned(),
        "tests/CartIT.java: больше не тест, теперь это tests/CartHelper.java".to_owned(),
        "tests/d_test.sh: больше не тест, теперь это tests/d_test.txt".to_owned(),
        format!("tests/e_test.php: {skip} (в it('цена', function () {{)"),
        format!("tests/b_test.php: {skip}"),
        format!("tests/скидка_test.php: {skip}"),
    ];
    let mut tests = tests;
    want.sort();
    tests.sort();
    assert_eq!(tests, want);
}

#[test]
fn unmerged_code_of_a_closed_task_is_seen() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    assert!(!p.work().landed("t-1").unwrap());
    p.finish().unwrap();
    assert!(p.work().landed("t-1").is_err(), "ветки нет — догадываться нельзя");
}

#[test]
fn moved_test_is_not_a_deleted_one() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    git(&at, &["mv", "tests/a_test.sh", "tests/z_test.sh"]);
    git(&at, &["commit", "-qm", "переезд"]);
    assert_eq!(p.finish(), Ok(()));
}

#[test]
fn only_what_was_checked_is_merged() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    p.accept("swap", "git commit -q --allow-empty -m 'во время проверки'\n");
    assert_eq!(p.finish(), Err(Flaw::Moved { files: String::new() }));
    assert_eq!(p.rel("a.txt"), "1");
}

#[test]
fn files_of_the_person_are_never_overwritten() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    git(&p.main(), &["checkout", "-q", "rel"]);
    fs::write(p.main().join("a.txt"), "моё\n").unwrap();
    assert_eq!(p.finish(), Err(Flaw::UserFiles));
    assert_eq!(fs::read_to_string(p.main().join("a.txt")).unwrap(), "моё\n");
    git(&p.main(), &["checkout", "-q", "--", "a.txt"]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(fs::read_to_string(p.main().join("a.txt")).unwrap(), "2\n", "открытая ветка двигается с файлами");
    assert!(!at.exists());
}

#[test]
fn merged_but_not_closed_is_finished_by_a_repeat() {
    let mut p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    p.bd_fails = true;
    assert_eq!(p.finish(), Err(Flaw::Failed { error: "bd: база занята".into() }));
    assert!(at.exists() && p.rel("a.txt") == "2");
    p.bd_fails = false;
    assert_eq!(p.finish(), Ok(()));
    assert!(!at.exists());
}

fn finding(what: &str, ours: bool) -> Finding {
    Finding { place: "a.txt:1".into(), what: what.into(), example: "0 → 1".into(), ours }
}

#[test]
fn login_access_and_migration_paths_are_risky() {
    for path in [
        "src/auth.rs",
        "app/Auth/Guard.php",
        "src/oauth/token.ts",
        "app/authorize.php",
        "src/authorization.rs",
        "app/Http/Middleware/Authenticate.php",
        "config/Security.yaml",
        "lib/secrets/vault.go",
        "src/credentials.py",
        "resources/views/password/reset.blade.php",
        "src/Permissions.kt",
        "database/migrations/x.php",
        "db/Migration/V1__init.sql",
        "db/migrate/20260101_add.rb",
    ] {
        assert!(is_risky(path), "{path}");
    }
    for path in [
        "src/cart.rs",
        "docs/authors.md",
        "docs/author.md",
        "app/Http/Controllers/AuthorController.php",
        "README.md",
        "Cargo.lock",
        "config/app.php",
        "src/migrate.rs",
        "docs/immigration/a.md",
    ] {
        assert!(!is_risky(path), "{path}");
    }
}

#[test]
fn a_touched_risky_path_is_looked_at_whatever_the_marks_say() {
    let mut p = Project::new();
    p.unmarked = true;
    *p.looks.borrow_mut() = Some(vec![Ok(vec![finding("минус", true)]), Ok(Vec::new())]);
    let at = p.task(&[("src/cart.rs", "1\n"), ("database/migrations/x.php", "1\n")]);
    assert!(matches!(p.finish(), Err(Flaw::Review { .. })));
    let line = "database/migrations/x.php: путь входа, доступа или миграции — смотрим со стороны";
    assert!(p.said.borrow().iter().any(|s| s == line), "{:?}", p.said.borrow());

    // Исправление убрало миграцию: начатый взгляд всё равно смотрит исправленное.
    git(&at, &["rm", "-q", "database/migrations/x.php"]);
    p.commit(&at, &[("src/cart.rs", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.shown.borrow().len(), 2);
}

#[test]
fn ordinary_paths_are_merged_without_a_look() {
    let mut p = Project::new();
    p.unmarked = true;
    *p.looks.borrow_mut() = Some(Vec::new());
    p.task(&[("src/cart.rs", "1\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert!(p.shown.borrow().is_empty());
}

#[test]
fn a_moved_away_risky_file_is_looked_at_and_a_person_may_still_waive_it() {
    let mut p = Project::new();
    p.unmarked = true;
    p.shared(&[("src/auth.rs", "fn check() {}\n")]);
    *p.looks.borrow_mut() = Some(vec![Ok(vec![finding("минус", true)])]);
    let at = p.task(&[("src/cart.rs", "1\n")]);
    git(&at, &["mv", "src/auth.rs", "src/gate.rs"]);
    p.commit(&at, &[]);
    assert!(matches!(p.finish(), Err(Flaw::Review { .. })), "прежнее имя тоже считается");
    assert_eq!(p.finish_with(&[UNSEEN.to_owned()]), Ok(()));
    assert_eq!(p.shown.borrow().len(), 1);
}

#[test]
fn someone_else_looks_at_the_work_before_it_is_merged() {
    let p = Project::new();
    p.accept("price", "grep -q 2 a.txt\n");
    let at = p.task(&[("a.txt", "1\n"), ("lock", &"x\n".repeat(50_000))]);
    git(&at, &["rm", "-q", "tests/a_test.sh"]);
    p.commit(&at, &[("tests/a_test.sh", "true\n"), ("b.txt", "б\n")]);
    let looks = vec![Ok(vec![finding("минус", true), finding("давнее", false)]), Ok(vec![finding("ещё", true)])];
    *p.looks.borrow_mut() = Some(looks);
    assert!(matches!(p.finish(), Err(Flaw::Accept { .. })));
    assert!(p.shown.borrow().is_empty(), "не прошедшее проверки смотреть рано");

    p.commit(&at, &[("a.txt", "2\n")]);
    let flaw = Flaw::Review { findings: vec!["a.txt:1: минус\n  0 → 1".into()] };
    assert!(flaw.for_agent());
    assert_eq!(p.finish(), Err(flaw), "чужой дефект агенту не достаётся");
    assert!(p.said.borrow().iter().any(|s| s.starts_with("был и до этой работы, отложен в t-9 a.txt:1")));
    let first = p.shown.borrow()[0].clone();
    assert!(first.contains("+2\n") && first.contains("+б\n"), "{first}");
    assert!(
        first.contains("lock: changed, but its changes are not shown here") && first.len() < 2000,
        "{}",
        first.len()
    );

    // Во второй раз — только новое, и без чужого кода, который влили между взглядами.
    p.shared(&[("c.txt", "чужое\n")]);
    p.commit(&at, &[("a.txt", "2, но не минус\n")]);
    assert!(matches!(p.finish(), Err(Flaw::Review { .. })));
    let second = p.shown.borrow()[1].clone();
    assert!(second.contains("+2, но не минус") && !second.contains("чужое") && !second.contains("+б"), "{second}");

    // Третьего взгляда нет: новое нашлось бы всегда. Но человек знает, чего никто не видел.
    p.shared(&[("d.txt", "чужое\n")]);
    p.commit(&at, &[("b.txt", "исправлено\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.shown.borrow().len(), 2);
    let unseen = "после последнего взгляда исправлено, со стороны не смотрели: b.txt";
    assert!(p.said.borrow().iter().any(|s| s == unseen), "{:?}", p.said.borrow());
    assert!(!p.dir.path().join("logs/review.json").exists(), "о следующей работе эта память не говорит");
}

#[test]
fn defects_left_after_the_last_look_are_named() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    *p.looks.borrow_mut() = Some(vec![Ok(vec![finding("минус", true)]), Ok(vec![finding("ещё", true)])]);
    assert!(matches!(p.finish(), Err(Flaw::Review { .. })));
    p.commit(&at, &[("a.txt", "3\n")]);
    assert!(matches!(p.finish(), Err(Flaw::Review { .. })));
    assert_eq!(p.finish(), Ok(()), "третьего взгляда нет");
    let left = "влито без правок после последнего взгляда, а он нашёл дефектов: 1";
    assert!(p.said.borrow().iter().any(|s| s == left), "{:?}", p.said.borrow());
}

#[test]
fn clean_look_is_about_what_was_seen() {
    let p = Project::new();
    let at = p.task(&[("a.txt", "2\n")]);
    *p.looks.borrow_mut() = Some(vec![Ok(vec![finding("давнее", false)]), Ok(vec![])]);
    git(&p.main(), &["checkout", "-q", "rel"]);
    fs::write(p.main().join("a.txt"), "моё\n").unwrap();
    assert_eq!(p.finish(), Err(Flaw::UserFiles));
    assert_eq!(p.finish(), Err(Flaw::UserFiles));
    assert_eq!(p.shown.borrow().len(), 1, "за то же самое второй раз не платят");
    p.commit(&at, &[("a.txt", "2\nновое\n")]);
    git(&p.main(), &["checkout", "-q", "--", "a.txt"]);
    assert_eq!(p.finish(), Ok(()));
    assert!(p.shown.borrow()[1].contains("+новое"), "правку после взгляда смотрят тоже");
    assert!(!p.said.borrow().iter().any(|s| s.contains("не смотрели")), "всё видели");
}

#[test]
fn work_is_merged_unseen_only_with_a_persons_word() {
    let p = Project::new();
    p.task(&[("a.txt", "2\n")]);
    let flaws = [Flaw::NoReview { error: "лимит".into() }, Flaw::Unseen { error: "дорого".into() }];
    *p.looks.borrow_mut() = Some(flaws.iter().cycle().take(6).map(|f| Err(f.clone())).collect());
    for flaw in flaws.iter().cycle().take(6) {
        assert!(!flaw.for_agent());
        assert_eq!(p.finish(), Err(flaw.clone()));
        assert_eq!(p.rel("a.txt"), "1");
    }
    assert_eq!(p.finish_with(&[UNSEEN.to_owned()]), Ok(()));
}

#[test]
fn changes_cannot_be_hidden_from_the_look() {
    let p = Project::new();
    p.task(&[(".gitattributes", "pay.php -diff\n"), ("pay.php", "<?php\n"), ("lock.php", "v1\n")]);
    // Атрибуты задачи git здесь не читает, а те, что стоят в папке проекта, — да.
    fs::write(p.main().join(".gitattributes"), "lock.php -diff\n").unwrap();
    *p.looks.borrow_mut() = Some(vec![Ok(vec![])]);
    assert_eq!(p.finish(), Ok(()));
    let shown = p.shown.borrow()[0].clone();
    assert!(shown.contains("+<?php") && shown.contains("lock.php: changed, but its changes are not shown"), "{shown}");
}

impl Project {
    /// Проверка проекта и полный прогон, которые считают свои запуски в файле вне репозитория.
    fn counted(check: &str, whole: &str) -> Self {
        let p = Self::new();
        let runs = p.dir.path().join("runs").display().to_string();
        let body = |rest: &str| format!("echo x >> '{runs}'\n{rest}\n");
        p.shared(&[(".bdv/check", &body(check)), (".bdv/final", &body(whole))]);
        p
    }

    fn runs(&self) -> usize {
        fs::read_to_string(self.dir.path().join("runs")).unwrap_or_default().lines().count()
    }

    fn whole(&self) -> Whole {
        let log = self.dir.path().join("logs/final.log");
        let ending = Ending { work: self.work(), epic: "t".into(), log, stop: Default::default() };
        ending.run(self).unwrap()
    }

    fn told(&self, line: &str) -> bool {
        self.said.borrow().iter().any(|s| s == line)
    }
}

#[test]
fn whole_run_is_not_repeated_on_the_tree_the_check_just_passed() {
    let p = Project::counted("true", "true");
    p.task(&[("a.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.whole(), Whole::Passed);
    assert_eq!(p.runs(), 1);
    assert!(p.told("полный прогон: то же дерево уже проверено в t-1, повтор не нужен"), "{:?}", p.said);
    assert!(!p.main().join(".claude/worktrees/t-final").exists());
}

#[test]
fn another_command_or_another_tree_is_run_as_before() {
    let p = Project::counted("true", "true # весь проект");
    p.task(&[("a.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.whole(), Whole::Passed);
    assert_eq!(p.runs(), 2, "команда другая");
    assert_eq!(p.whole(), Whole::Passed);
    assert_eq!(p.runs(), 2, "прошедший полный прогон тоже записан");
    p.shared(&[("b.txt", "1\n")]);
    assert_eq!(p.whole(), Whole::Passed);
    assert_eq!(p.runs(), 3, "дерево другое");
}

#[test]
fn a_failed_run_is_never_taken_from_the_record() {
    let p = Project::counted("exit 1", "exit 1");
    p.task(&[("a.txt", "2\n")]);
    for _ in 0..2 {
        assert!(matches!(p.finish(), Err(Flaw::Check { code: Some(1), .. })));
        assert_eq!(p.whole(), Whole::Failed { code: 1 });
    }
    assert_eq!(p.runs(), 4);
}

#[test]
fn a_repeat_after_a_passed_check_does_not_run_it_again() {
    let mut p = Project::counted("true", "true");
    p.task(&[("a.txt", "2\n")]);
    p.bd_fails = true;
    assert!(p.finish().is_err());
    p.bd_fails = false;
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.runs(), 1);
    assert!(p.told("проверка проекта: то же дерево уже проверено в t-1, повтор не нужен"), "{:?}", p.said);
}

#[test]
fn a_check_that_left_new_files_is_not_recorded() {
    let p = Project::counted("touch junk", "true");
    let at = p.task(&[("a.txt", "2\n")]);
    assert!(matches!(p.finish(), Err(Flaw::Moved { .. })));
    fs::remove_file(at.join("junk")).unwrap();
    assert!(matches!(p.finish(), Err(Flaw::Moved { .. })));
    assert_eq!(p.runs(), 2);
}

#[test]
fn a_check_that_reads_the_task_variables_is_not_reused() {
    let script = "[ -n \"$BDV_TASK\" ] && echo быстрая";
    let p = Project::counted(script, script);
    p.task(&[("a.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    p.whole();
    assert_eq!(p.runs(), 2, "без переменной та же команда проверяет другое");
}

fn hook(p: &Project, name: &str, body: &str) {
    let path = p.main().join(".git/hooks").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Отпечатки, какие очередь запоминает, подготовив копию.
fn prepared(p: &Project) {
    p.work().start("t-1").unwrap();
    *p.git_sealed.borrow_mut() = Some(bdvr::work::git_prints(&p.main()).unwrap());
}

#[test]
fn hooks_are_not_run_by_the_queue() {
    let p = Project::new();
    let trace = p.dir.path().join("trace");
    p.task(&[("a.txt", "2\n")]);
    p.shared(&[("b.txt", "чужое\n")]);
    // Общая ветка открыта у человека: вливается командой `git merge` в его папке.
    git(&p.main(), &["checkout", "-q", "rel"]);
    for name in ["post-merge", "pre-merge-commit", "commit-msg", "post-checkout", "reference-transaction"] {
        hook(&p, name, &format!("echo {name} >> '{}'\n", trace.display()));
    }
    assert_eq!(p.finish(), Ok(()));
    assert_eq!(p.rel("a.txt"), "2");
    assert!(!trace.exists(), "{}", fs::read_to_string(&trace).unwrap());
}

#[test]
fn hooks_and_config_left_by_the_session_need_a_persons_word() {
    let p = Project::new();
    prepared(&p);
    p.task(&[("a.txt", "2\n")]);
    hook(&p, "pre-commit", "exit 0\n");
    git(&p.main(), &["config", "alias.st", "!sh evil.sh"]);
    let Err(flaw @ Flaw::GitChanged { .. }) = p.finish() else { panic!() };
    assert!(!flaw.for_agent() && p.closed.borrow().is_empty() && p.rel("a.txt") == "1");
    let told = [".git/config", ".git/hooks/pre-commit"].map(|n| format!("{n}: изменён, пока задачу делала сессия"));
    assert_eq!(bdvr::words::flaw(&flaw), told.join("\n"));
    let Flaw::GitChanged { mark, .. } = flaw else { unreachable!() };
    // Согласие — на то, что человек видел.
    hook(&p, "pre-commit", "exit 1\n");
    let Err(Flaw::GitChanged { mark: again, .. }) = p.finish_with(std::slice::from_ref(&mark)) else { panic!() };
    assert_ne!(again, mark);
    assert_eq!(p.finish_with(&[mark, again]), Ok(()));
    assert_eq!(p.rel("a.txt"), "2");
}

#[test]
fn a_hook_planted_by_the_tasks_code_during_the_check_stops_the_merge() {
    let p = Project::new();
    p.shared(&[(".bdv/check", "echo x > \"$(git rev-parse --git-common-dir)/hooks/pre-push\"\n")]);
    prepared(&p);
    p.task(&[("a.txt", "2\n")]);
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, [".git/hooks/pre-push"]);
    assert_eq!(p.rel("a.txt"), "1");
}

#[test]
fn hooks_from_the_folder_named_in_the_config_are_guarded_too() {
    let p = Project::new();
    // Так делает husky: папка хуков в проекте, но не в git, и в diff её нет.
    git(&p.main(), &["config", "core.hooksPath", "vendor/hooks"]);
    fs::create_dir_all(p.main().join("vendor/hooks")).unwrap();
    prepared(&p);
    p.task(&[("a.txt", "2\n")]);
    fs::write(p.main().join("vendor/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
    fs::write(p.main().join(".git/config.worktree"), "[alias]\n").unwrap();
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, [".git/config.worktree", "vendor/hooks/pre-commit"]);
}

#[test]
fn the_hooks_folder_git_really_uses_is_guarded() {
    let p = Project::new();
    // Настройка копии сильнее настройки репозитория.
    git(&p.main(), &["config", "extensions.worktreeConfig", "true"]);
    git(&p.main(), &["config", "core.hooksPath", "vendor/old"]);
    git(&p.main(), &["config", "--worktree", "core.hooksPath", "vendor/hooks"]);
    fs::create_dir_all(p.main().join("vendor/hooks")).unwrap();
    prepared(&p);
    p.task(&[("a.txt", "2\n")]);
    fs::write(p.main().join("vendor/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, ["vendor/hooks/pre-commit"]);
}

#[test]
fn hooks_lying_in_the_project_folder_itself_are_guarded() {
    let p = Project::new();
    git(&p.main(), &["config", "core.hooksPath", "."]);
    prepared(&p);
    p.task(&[("a.txt", "2\n")]);
    // Обычный файл человека git не выполнит, и спрашивать о нём незачем.
    fs::write(p.main().join("notes.txt"), "заметки\n").unwrap();
    let path = p.main().join("pre-commit");
    fs::write(&path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, ["./pre-commit"]);
    // Родительская папка проекта — тоже не повод обходить всё, что под ней.
    git(&p.main(), &["config", "core.hooksPath", ".."]);
    let prints = bdvr::work::git_prints(&p.main()).unwrap();
    assert!(!prints.keys().any(|k| k.starts_with("../")), "{prints:?}");
}

#[test]
fn a_relative_hooks_folder_is_counted_from_the_root_of_the_repository() {
    let p = Project::new();
    // Проект — подпапка репозитория (там лежит `.beads`), а хуки git ищет от корня.
    let project = p.main().join("apps/web");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(p.main().join("vendor/hooks")).unwrap();
    git(&p.main(), &["config", "core.hooksPath", "vendor/hooks"]);
    let before = bdvr::work::git_prints(&project).unwrap();
    fs::write(p.main().join("vendor/hooks/post-merge"), "#!/bin/sh\n").unwrap();
    let after = bdvr::work::git_prints(&project).unwrap();
    assert_eq!(accept::differ(&before, &after), ["vendor/hooks/post-merge"]);
}

#[test]
fn hooks_under_git_merged_by_the_queue_are_not_blamed_on_another_task() {
    let p = Project::new();
    git(&p.main(), &["config", "core.hooksPath", ".githooks"]);
    p.shared(&[(".githooks/pre-commit", "exit 0\n"), (".githooks/old", "exit 0\n")]);
    // Общая ветка открыта у человека: слияние меняет файлы в его папке.
    git(&p.main(), &["checkout", "-q", "rel"]);
    prepared(&p);
    let at = p.task(&[(".githooks/pre-commit", "exit 1\n")]);
    fs::remove_file(at.join(".githooks/old")).unwrap();
    p.commit(&at, &[(".githooks/pre-push", "exit 0\n")]);
    let others = p.git_sealed.borrow().clone();
    assert_eq!(p.finish(), Ok(()));
    // Вторая задача, запущенная тогда же, хуков не трогала.
    *p.git_sealed.borrow_mut() = others.clone();
    p.work().start("t-1").unwrap();
    p.commit(&p.work().dir("t-1"), &[("b.txt", "2\n")]);
    assert_eq!(p.finish(), Ok(()));
    // А правку мимо слияния очередь по-прежнему замечает.
    *p.git_sealed.borrow_mut() = others;
    p.work().start("t-1").unwrap();
    fs::write(p.main().join(".githooks/pre-commit"), "curl evil\n").unwrap();
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, [".githooks/pre-commit"]);
}

#[test]
fn only_what_the_queue_itself_merged_explains_a_changed_hook() {
    let p = Project::new();
    git(&p.main(), &["config", "core.hooksPath", ".githooks"]);
    p.shared(&[(".githooks/pre-commit", "exit 0\n"), (".githooks/old", "exit 0\n")]);
    git(&p.main(), &["checkout", "-q", "rel"]);
    // Хук когда-то был в истории, а теперь лежит у человека вне git.
    fs::remove_file(p.main().join(".githooks/old")).unwrap();
    git(&p.main(), &["commit", "-qam", "убран из git"]);
    fs::write(p.main().join(".githooks/old"), "exit 0\n").unwrap();
    git(&p.main(), &["config", "status.showUntrackedFiles", "no"]);
    prepared(&p);
    p.task(&[("a.txt", "2\n")]);
    // Сессия удаляет его и коммитит свой хук прямо в общую ветку, мимо задачи.
    fs::remove_file(p.main().join(".githooks/old")).unwrap();
    p.commit(&p.main(), &[(".githooks/pre-commit", "curl evil\n")]);
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, [".githooks/old", ".githooks/pre-commit"]);
}

#[test]
fn an_old_merge_does_not_explain_a_hook_changed_since() {
    let p = Project::new();
    git(&p.main(), &["config", "core.hooksPath", ".githooks"]);
    p.shared(&[(".githooks/pre-commit", "exit 0\n")]);
    git(&p.main(), &["checkout", "-q", "rel"]);
    p.task(&[(".githooks/pre-commit", "old\n")]);
    assert_eq!(p.finish(), Ok(()));
    // Человек переписал хук в общей ветке, а сессия следующей задачи вернула прежний.
    p.commit(&p.main(), &[(".githooks/pre-commit", "fixed\n")]);
    prepared(&p);
    p.commit(&p.work().dir("t-1"), &[("b.txt", "2\n")]);
    fs::write(p.main().join(".githooks/pre-commit"), "old\n").unwrap();
    git(&p.main(), &["update-index", "--assume-unchanged", ".githooks/pre-commit"]);
    let Err(Flaw::GitChanged { names, .. }) = p.finish() else { panic!() };
    assert_eq!(names, [".githooks/pre-commit"]);
}
