//! Разговор с сервером: настоящий git и голый репозиторий рядом вместо сервера.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use bdvr::remote::{self, Remote, Request, Sent};
use bdvr::work::Work;
use tempfile::TempDir;

fn git(at: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(at).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Проект, его сервер и второй человек со своей копией.
struct Stand {
    dir: TempDir,
}

impl Stand {
    fn new() -> Self {
        let stand = Self { dir: TempDir::new().unwrap() };
        git(stand.dir.path(), &["init", "-q", "--bare", "-b", "main", "server"]);
        git(stand.dir.path(), &["init", "-q", "-b", "main", "shop"]);
        stand.named(&stand.shop());
        stand.commit(&stand.shop(), "a.txt", "1\n");
        git(&stand.shop(), &["branch", "develop"]);
        git(&stand.shop(), &["remote", "add", "origin", "../server"]);
        git(&stand.shop(), &["push", "-q", "origin", "main", "develop"]);
        git(stand.dir.path(), &["clone", "-q", "-b", "develop", "server", "other"]);
        stand.named(&stand.other());
        stand
    }

    fn named(&self, at: &Path) {
        for (key, value) in [("user.name", "t"), ("user.email", "t@t")] {
            git(at, &["config", key, value]);
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }

    fn shop(&self) -> PathBuf {
        self.at("shop")
    }

    fn other(&self) -> PathBuf {
        self.at("other")
    }

    fn work(&self) -> Work {
        Work { project: self.shop(), into: "rel".into(), base: Some("develop".into()), agreed: None, build: vec![] }
    }

    fn commit(&self, at: &Path, file: &str, body: &str) -> String {
        fs::write(at.join(file), body).unwrap();
        git(at, &["add", "-A"]);
        git(at, &["commit", "-qm", file]);
        git(at, &["rev-parse", "HEAD"])
    }

    /// Второй человек продолжил ветку на сервере.
    fn others(&self, branch: &str, file: &str) -> String {
        git(&self.other(), &["fetch", "-q"]);
        git(&self.other(), &["checkout", "-q", "-B", branch, &format!("origin/{branch}")]);
        let commit = self.commit(&self.other(), file, "чужое\n");
        git(&self.other(), &["push", "-q", "origin", branch]);
        commit
    }

    /// Вершина ветки на сервере; `None` — её там нет.
    fn there(&self, branch: &str) -> Option<String> {
        let all = git(&self.at("server"), &["for-each-ref", "--format=%(refname) %(objectname)"]);
        let name = format!("refs/heads/{branch} ");
        all.lines().find_map(|line| line.strip_prefix(&name).map(str::to_owned))
    }
}

#[test]
fn a_branch_on_the_server_is_only_continued() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let first = s.commit(&s.shop(), "b.txt", "1\n");
    assert_eq!(remote.push(&first, "rel").unwrap(), Sent::Done(None));
    assert_eq!(s.there("rel"), Some(first.clone()));
    assert_eq!(remote.known("rel").unwrap(), Some(first));
    let second = s.commit(&s.shop(), "b.txt", "2\n");
    assert_eq!(remote.push(&second, "rel").unwrap(), Sent::Done(None));

    let theirs = s.others("rel", "c.txt");
    let third = s.commit(&s.shop(), "b.txt", "3\n");
    assert_eq!(remote.push(&third, "rel").unwrap(), Sent::Behind);
    assert_eq!(s.there("rel"), Some(theirs), "чужой коммит на месте");
}

#[test]
fn only_what_is_on_the_server_comes_from_it() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let theirs = s.others("develop", "c.txt");
    // Ветка с таким же концом имени — другая ветка.
    git(&s.other(), &["push", "-q", "origin", "HEAD:refs/heads/x/refs/heads/rel"]);
    let there = remote.fetch(&["rel", "develop"]).unwrap();
    assert_eq!(there.into_iter().collect::<Vec<_>>(), [("develop".to_owned(), theirs.clone())]);
    assert_eq!(git(&s.shop(), &["show", &format!("{theirs}:c.txt")]), "чужое", "вместе с кодом");
    assert_ne!(git(&s.shop(), &["rev-parse", "develop"]), theirs, "своя ветка не двигается");
}

#[test]
fn a_branch_with_new_commits_is_not_deleted() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let ours = s.commit(&s.shop(), "b.txt", "1\n");
    remote.push(&ours, "rel").unwrap();
    let theirs = s.others("rel", "c.txt");
    assert_eq!(remote.drop("rel").unwrap(), Sent::Behind);
    assert_eq!(s.there("rel"), Some(theirs));

    remote.fetch(&["rel"]).unwrap();
    assert_eq!(remote.drop("rel").unwrap(), Sent::Done(None));
    assert_eq!((s.there("rel"), remote.known("rel").unwrap()), (None, None));
    assert_eq!(remote.drop("rel").unwrap(), Sent::Done(None), "о ветке не знают — удалять нечего");

    // Её уже удалил сервер, приняв pull request.
    remote.push(&ours, "rel").unwrap();
    git(&s.at("server"), &["branch", "-D", "rel"]);
    assert_eq!(remote.drop("rel").unwrap(), Sent::Done(None));
    assert_eq!(remote.known("rel").unwrap(), None);
}

#[test]
fn the_server_is_origin_or_the_only_one() {
    let s = Stand::new();
    let name = || Remote::of(&s.work()).unwrap().map(|remote| remote.name);
    assert_eq!(name().as_deref(), Some("origin"));
    git(&s.shop(), &["remote", "add", "backup", "../server"]);
    assert_eq!(name().as_deref(), Some("origin"));
    git(&s.shop(), &["remote", "rename", "origin", "main"]);
    assert_eq!(name(), None, "из двух чужих не выбирают");
    git(&s.shop(), &["remote", "remove", "backup"]);
    assert_eq!(name().as_deref(), Some("main"));
    git(&s.shop(), &["remote", "remove", "main"]);
    assert_eq!(name(), None);
}

#[test]
fn a_refusal_is_told_and_nothing_is_lost() {
    let s = Stand::new();
    let hook = s.at("server").join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\necho 'error: develop is protected' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let work = s.work();
    let ours = s.commit(&s.shop(), "b.txt", "1\n");
    let said = std::cell::RefCell::new(Vec::new());
    let say = |text: &str| said.borrow_mut().push(text.to_owned());
    assert!(remote::deliver(&work, &ours, "develop", &say).unwrap(), "слиянию отказ не мешает");
    assert!(said.borrow()[0].contains("develop is protected"), "{said:?}");
    assert!(said.borrow()[0].contains("git push origin develop"), "{said:?}");

    // Сервера нет: ни отправка, ни забор не ждут и не падают без слов.
    git(&s.shop(), &["remote", "set-url", "origin", "../nowhere"]);
    assert!(remote::deliver(&work, &ours, "develop", &say).unwrap());
    assert!(said.borrow()[1].contains("не отправлена"), "{said:?}");
    assert!(Remote::of(&work).unwrap().unwrap().fetch(&["develop"]).is_err());

    git(&s.shop(), &["remote", "remove", "origin"]);
    assert!(remote::deliver(&work, &ours, "develop", &say).unwrap());
    assert!(said.borrow()[2].contains("нет удалённого репозитория"), "{said:?}");
}

#[test]
fn a_branch_is_pulled_only_forward() {
    let s = Stand::new();
    let work = s.work();
    assert_eq!(remote::refresh(&work, "develop").unwrap(), None);
    let was = git(&s.shop(), &["rev-parse", "develop"]);
    let theirs = s.others("develop", "c.txt");
    let (server, range) = remote::refresh(&work, "develop").unwrap().unwrap();
    assert_eq!((server.as_str(), range), ("origin", (was, theirs.clone())));
    assert_eq!(git(&s.shop(), &["rev-parse", "develop"]), theirs);

    git(&s.shop(), &["checkout", "-q", "develop"]);
    let ours = s.commit(&s.shop(), "b.txt", "1\n");
    s.others("develop", "d.txt");
    assert_eq!(remote::refresh(&work, "develop").unwrap(), None, "свой коммит не теряется");
    assert_eq!(git(&s.shop(), &["rev-parse", "develop"]), ours);
}

#[test]
fn a_request_without_github_is_left_to_the_person() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let ask = |offered: Option<&str>| {
        remote.request("develop", "rel", "Скидка", "- t-1: Скидка", offered.map(str::to_owned)).unwrap()
    };
    let url = "https://git.example.com/shop/-/merge_requests/new?source=rel";
    assert_eq!(ask(Some(url)), Request::Offered(url.to_owned()));
    assert!(matches!(ask(None), Request::Not(_)));
}

#[test]
fn a_tag_goes_to_the_server_once() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    git(&s.shop(), &["tag", "-a", "-m", "v1.0.0", "v1.0.0"]);
    assert_eq!(remote.push_tag("v1.0.0").unwrap(), Sent::Done(None));
    assert_eq!(git(&s.at("server"), &["tag"]), "v1.0.0");
    git(&s.shop(), &["tag", "-d", "v1.0.0"]);
    s.commit(&s.shop(), "b.txt", "1\n");
    git(&s.shop(), &["tag", "-a", "-m", "v1.0.0", "v1.0.0"]);
    assert!(matches!(remote.push_tag("v1.0.0").unwrap(), Sent::Refused(_)), "чужой выпуск не переписать");
}
