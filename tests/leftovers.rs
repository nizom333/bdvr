//! `bdvr clean`: «Решите сами» и «Устарело» — только отчёт, ничего из этого не удаляется.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use bdvr::clean::Clean;
use bdvr::leftovers::Report;
use bdvr::model::{Issue, Status};
use bdvr::work::Work;
use jiff::Timestamp;
use tempfile::TempDir;

struct Project {
    _dir: TempDir,
    main: PathBuf,
    boards: PathBuf,
}

fn git(at: &Path, args: &[&str]) {
    let out = Command::new("git").current_dir(at).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn put(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

impl Project {
    fn new(tracked: &[(&str, &str)]) -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (main, boards) = (root.join("shop"), root.join("boards"));
        fs::create_dir_all(&boards).unwrap();
        put(
            &main.join(".gitignore"),
            ".claude\n.env*\n*.log\n*.pem\n*.sqlite\ntarget\nnode_modules\nstorage\nprivate\n",
        );
        for (file, body) in tracked {
            put(&main.join(file), body);
        }
        git(&main, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "t"), ("user.email", "t@t")] {
            git(&main, &["config", k, v]);
        }
        git(&main, &["add", "-f", "."]);
        git(&main, &["commit", "-qm", "start"]);
        Self { _dir: dir, main, boards }
    }

    fn clean(&self) -> Clean {
        let work = Work {
            project: self.main.clone(),
            into: String::new(),
            base: Some("main".into()),
            agreed: None,
            build: vec![],
        };
        Clean {
            work,
            root: self.boards.clone(),
            log_days: 30,
            keep_days: 30,
            now: Timestamp::now(),
            servers: Vec::new(),
            held: false,
        }
    }

    fn report(&self, tasks: &[Issue]) -> Report {
        self.clean().report(tasks).unwrap()
    }
}

fn doubts(report: &Report) -> Vec<&str> {
    report.doubt.iter().map(|d| d.what.as_str()).collect()
}

fn task(id: &str) -> Issue {
    Issue { id: id.into(), status: Status::InProgress, ..Issue::default() }
}

#[test]
fn untracked_files_build_folders_and_foreign_logs_are_shown_with_size() {
    let p = Project::new(&[("src/a.rs", "fn a() {}\n"), ("build/tool.rs", "// исходник\n")]);
    for file in ["notes.txt", "drafts/one.txt", "drafts/two.txt", "src/new.rs", "build/extra.rs"] {
        put(&p.main.join(file), "x\n");
    }
    for file in ["target/debug/out", "web/dist/app.js", "server.log", "logs/a.txt", "logs/b.log"] {
        put(&p.main.join(file), "x\n");
    }
    put(&p.main.join("node_modules/x/index.js"), "x\n");
    put(&p.main.join("private/idea.txt"), "игнорируется — не мусор");

    let report = p.report(&[]);
    let mut shown = doubts(&report);
    shown.sort_unstable();
    assert_eq!(
        shown,
        ["build/extra.rs", "drafts/", "logs/", "notes.txt", "server.log", "src/new.rs", "target/", "web/dist/"]
    );
    assert!(report.doubt.iter().all(|d| d.size.is_some_and(|s| s > 0)), "{:?}", report.doubt);
}

#[test]
fn secrets_bases_and_data_are_not_even_named() {
    let p = Project::new(&[("a.rs", "x\n")]);
    let secret = [
        ".env",
        ".env.production",
        "conf/.env.local",
        "server.pem",
        "id_rsa",
        "data.sqlite",
        "app.db",
        "app.db-wal",
        "dump.sql.gz",
        "secrets.yaml",
        ".npmrc",
        "pgdata/base/1",
        "storage/app/upload.bin",
        ".beads/dolt/x",
        "keys/only.key",
    ];
    for file in secret {
        put(&p.main.join(file), "тайна");
    }
    put(&p.main.join("mixed/readme"), "x\n");
    put(&p.main.join("mixed/token.pem"), "тайна");
    assert_eq!(doubts(&p.report(&[])), ["mixed/"]);
}

#[test]
fn unreferenced_scripts_and_documents_but_not_tests_or_entry_points() {
    let p = Project::new(&[
        ("Makefile", "run:\n\tsh scripts/used.sh\n"),
        ("README.md", "см. docs/used.md\n"),
        ("scripts/used.sh", "x\n"),
        ("scripts/lost.sh", "# lost.sh сам о себе\n"),
        ("scripts/seed.py", "x\n"),
        ("docs/used.md", "x\n"),
        ("docs/lost.md", "x\n"),
        ("tests/run.sh", "x\n"),
        ("scripts/test_load.py", "x\n"),
        ("tools/main.py", "x\n"),
        ("bin/deploy.sh", "x\n"),
        ("src/model.py", "x\n"),
        ("CHANGELOG.md", "x\n"),
        ("sub/AGENTS.md", "x\n"),
    ]);
    let report = p.report(&[]);
    assert_eq!(doubts(&report), ["docs/lost.md", "scripts/lost.sh", "scripts/seed.py"]);
}

#[test]
fn foreign_branches_are_shown_and_queue_branches_are_not() {
    let p = Project::new(&[("a.rs", "x\n")]);
    for branch in ["t-1", "t-1-integration", "night-integration", "mine", "develop"] {
        git(&p.main, &["branch", branch]);
    }
    let copy = p.main.parent().unwrap().join("own");
    git(&p.main, &["worktree", "add", "-q", "-b", "wip/x", &copy.display().to_string()]);
    put(&copy.join("b.txt"), "x\n");
    git(&copy, &["add", "."]);
    git(&copy, &["commit", "-qm", "x"]);
    let mut grouped = task("t-1");
    grouped.labels = vec!["group:night".into()];

    let report = p.report(&[grouped]);
    assert_eq!(doubts(&report), ["ветка mine", "ветка wip/x"]);
    assert!(report.doubt[0].why.contains("влита"), "{}", report.doubt[0].why);
    assert!(report.doubt[1].why.contains("не влита"), "{}", report.doubt[1].why);
    assert_eq!(report.doubt[0].size, None);
    assert!(report.doubt[1].size.is_some_and(|s| s > 0), "у копии есть размер");
}

#[test]
fn missing_paths_are_named_with_file_and_line() {
    let text = "# x\n\
        Код в `src/a.rs:3`, `a.rs`, `./docs/` и [план](docs/plan.md#этапы).\n\
        Нет `src/gone.rs`, `old/`, `lost.toml` и [этого](docs/no.md).\n\
        Чужое, в git его не было: `package.json`, `.husky/`, `ci/none.yml` и [это](docs/other.md).\n\
        Не пути: `Queue.step`, `a/b`, `*.sqlite`, `~/.config/x.json`, `<dir>/x.md`, `bd list --json`.\n\
        Не проверяется: `.env.local`, `certs/x.pem`, `target/check.log`, `run.log`, `node_modules/x/y.js`,\n\
        `new:src/later.rs`, `.claude/settings.local.json`, [сайт](https://example.com/a.md).\n\
        ```sh\n\
        cat `no/such.rs`\n\
        ```\n";
    let p = Project::new(&[
        ("src/a.rs", "x\n"),
        ("docs/plan.md", "README.md\n"),
        ("README.md", text),
        ("CLAUDE.md", "`no.md`\n"),
        ("src/gone.rs", "x\n"),
        ("old/x.md", "x\n"),
        ("lost.toml", "x = 1\n"),
        ("docs/no.md", "x\n"),
    ]);
    git(&p.main, &["rm", "-q", "src/gone.rs", "old/x.md", "docs/no.md"]);
    git(&p.main, &["mv", "lost.toml", "named.toml"]);
    git(&p.main, &["commit", "-qm", "x"]);
    let stale: Vec<String> = p.report(&[]).stale.iter().map(|s| format!("{}:{} {}", s.file, s.line, s.path)).collect();
    assert_eq!(
        stale,
        [
            "CLAUDE.md:1 no.md",
            "README.md:3 src/gone.rs",
            "README.md:3 old/",
            "README.md:3 lost.toml",
            "README.md:3 docs/no.md"
        ]
    );
}

#[test]
fn empty_project_has_nothing_to_report() {
    let p = Project::new(&[]);
    let report = p.report(&[]);
    assert!(report.doubt.is_empty() && report.stale.is_empty(), "{report:?}");
}

#[test]
fn removal_does_not_touch_what_the_report_shows() {
    let p = Project::new(&[("scripts/lost.sh", "x\n"), ("README.md", "`no.rs`\n")]);
    put(&p.main.join("notes.txt"), "x\n");
    put(&p.main.join("target/out"), "x\n");
    git(&p.main, &["branch", "mine"]);
    let clean = p.clean();
    let found = clean.scan(&[]).unwrap();
    clean.remove(&found.items, &[], &|_| {}).unwrap();
    assert_eq!(doubts(&clean.report(&[]).unwrap()), ["notes.txt", "target/", "scripts/lost.sh", "ветка mine"]);
    assert!(p.main.join("notes.txt").exists() && p.main.join("target/out").exists());
}
