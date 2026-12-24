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
    remote.share(&ours, "rel").unwrap();
    let theirs = s.others("rel", "c.txt");
    assert_eq!(remote.drop("rel", &ours).unwrap(), Sent::Behind);
    assert_eq!(s.there("rel"), Some(theirs.clone()));

    remote.fetch(&["rel"]).unwrap();
    assert_eq!(remote.drop("rel", &theirs).unwrap(), Sent::Done(None));
    assert_eq!((s.there("rel"), remote.known("rel").unwrap(), remote.made("rel").unwrap()), (None, None, false));

    // Её уже удалил сервер, приняв pull request.
    remote.share(&ours, "rel").unwrap();
    git(&s.at("server"), &["branch", "-D", "rel"]);
    assert_eq!(remote.drop("rel", &ours).unwrap(), Sent::Done(None));
    assert_eq!((remote.known("rel").unwrap(), remote.seen("rel").unwrap()), (None, None));
}

/// `refs/remotes` двигает любой `git fetch` человека: по ним чужой коммит выглядел бы уже взятым, а чужая ветка — своей.
#[test]
fn what_the_queue_left_on_the_server_it_remembers_itself() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let ours = s.commit(&s.shop(), "b.txt", "1\n");
    assert_eq!((remote.seen("rel").unwrap(), remote.made("rel").unwrap()), (None, false));
    remote.share(&ours, "rel").unwrap();
    assert_eq!((remote.seen("rel").unwrap(), remote.made("rel").unwrap()), (Some(ours.clone()), true));
    s.others("rel", "c.txt");
    git(&s.shop(), &["fetch", "-q", "--prune"]);
    assert_eq!(remote.seen("rel").unwrap(), Some(ours.clone()), "человек увидел чужое, а очередь его не брала");
    assert_eq!(git(&s.shop(), &["branch", "-a"]).matches("bdvr").count(), 0, "человеку эта память не мешает");

    // Эту ветку на сервере завёл сам человек.
    git(&s.shop(), &["push", "-q", "origin", "HEAD:refs/heads/mine"]);
    let more = s.commit(&s.shop(), "b.txt", "2\n");
    assert_eq!(remote.share(&more, "mine").unwrap(), Sent::Done(None));
    assert_eq!((remote.seen("mine").unwrap(), remote.made("mine").unwrap()), (Some(more), false));
}

#[test]
fn a_branch_rewritten_here_does_not_replace_the_one_on_the_server() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let first = s.commit(&s.shop(), "b.txt", "1\n");
    remote.share(&first, "rel").unwrap();
    git(&s.shop(), &["commit", "-q", "--amend", "-m", "переписано"]);
    let second = git(&s.shop(), &["rev-parse", "HEAD"]);
    assert_eq!(remote.share(&second, "rel").unwrap(), Sent::Rewritten);
    assert_eq!(s.there("rel"), Some(first));
    // Заменил сам человек.
    git(&s.shop(), &["push", "-q", "--force", "origin", "HEAD:refs/heads/rel"]);
    assert_eq!(remote.share(&second, "rel").unwrap(), Sent::Done(None));
    assert_eq!(remote.seen("rel").unwrap(), Some(second));
}

/// Для git такая ветка просто отстала, и отправка молча вернула бы убранное.
#[test]
fn what_was_taken_out_on_the_server_is_not_sent_again() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let first = s.commit(&s.shop(), "b.txt", "1\n");
    let second = s.commit(&s.shop(), "secret.txt", "лишнее\n");
    remote.share(&second, "rel").unwrap();
    git(&s.at("server"), &["branch", "-f", "rel", &first]);
    let third = s.commit(&s.shop(), "b.txt", "2\n");
    assert_eq!(remote.share(&third, "rel").unwrap(), Sent::Rewritten);
    assert_eq!(s.there("rel"), Some(first));

    // Убрали всю ветку: её заводят заново.
    git(&s.at("server"), &["branch", "-D", "rel"]);
    assert_eq!(remote.share(&third, "rel").unwrap(), Sent::Done(None));
    assert_eq!((s.there("rel"), remote.made("rel").unwrap()), (Some(third), true));
}

/// Успевший раньше узнаётся, даже если сдвинул ветку уже посреди отправки: сервер отвечает на это не «отстали», а сбоем.
/// Убранное из ветки до приёма не предлагают второй раз, а отправленное после приёма не считают принятым: ошибись очередь
/// в первом — вернулось бы лишнее, во втором — пропала бы работа.
#[test]
fn what_the_server_weighed_is_told_from_what_came_after() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let first = s.commit(&s.shop(), "b.txt", "1\n");
    let sent = s.commit(&s.shop(), "b.txt", "2\n");
    let more = s.commit(&s.shop(), "c.txt", "дописано на сервере\n");
    let anew = git(&s.shop(), &["commit-tree", "HEAD^{tree}", "-p", "develop", "-m", "переписано"]);
    remote.share(&sent, "rel").unwrap();
    let elsewhere = "f".repeat(40);
    let cases: [(&str, &str, Option<&String>, &[&String]); 9] = [
        ("как отдали", &sent, Some(&sent), &[&sent]),
        ("ещё и дописанное", &more, None, &[&more]),
        ("переписали", &anew, Some(&anew), &[&sent, &anew]),
        ("переписали и удалили ветку", &anew, None, &[&sent, &anew]),
        ("убрали конец", &first, Some(&first), &[&sent, &first]),
        ("конец отправлен после приёма", &first, Some(&sent), &[&first]),
        ("убрали конец или нет, не видно", &first, None, &[&first]),
        ("принятого здесь нет", &elsewhere, None, &[&sent]),
        ("принятого здесь нет, а отправлено уже новое", &elsewhere, Some(&sent), &[]),
    ];
    for (what, head, there, weighed) in cases {
        let said = remote.weighed("rel", &sent, head, there).unwrap();
        assert_eq!(said.iter().collect::<Vec<_>>(), weighed, "{what}");
    }
    // Память о ветке стёрли вместе с ней.
    remote.forget("rel").unwrap();
    assert_eq!(remote.weighed("rel", &sent, &elsewhere, None).unwrap(), [sent]);
}

#[test]
fn a_branch_moved_in_the_middle_of_a_push_is_behind() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let theirs = s.others("develop", "c.txt");
    git(&s.at("server"), &["branch", "-f", "develop", &format!("{theirs}~1")]);
    let hook = s.at("server").join("hooks/pre-receive");
    let body = format!("#!/bin/sh\nunset GIT_QUARANTINE_PATH\ngit update-ref refs/heads/develop {theirs}\n");
    fs::write(&hook, body).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    git(&s.shop(), &["checkout", "-q", "develop"]);
    let ours = s.commit(&s.shop(), "b.txt", "1\n");
    assert_eq!(remote.push(&ours, "develop").unwrap(), Sent::Behind);
    assert_eq!(s.there("develop"), Some(theirs));
}

/// Связь оборвалась, когда сервер уже всё записал: «не отправлено» было бы неправдой, а повтор — чужим коммитом.
#[test]
fn a_lost_answer_is_asked_again() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let hook = s.at("server").join("hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\n[ \"$1\" = committed ] && kill -9 $PPID\nexit 0\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let ours = s.commit(&s.shop(), "b.txt", "1\n");
    assert_eq!(remote.share(&ours, "rel").unwrap(), Sent::Done(None));
    assert_eq!((s.there("rel"), remote.made("rel").unwrap()), (Some(ours), true));
    git(&s.shop(), &["tag", "-a", "-m", "v1.0.0", "v1.0.0"]);
    assert_eq!(remote.push_tag("v1.0.0").unwrap(), Sent::Done(None));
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
    let deliver = || remote::deliver(&work, &ours, "develop", &say).unwrap();
    assert!(matches!(deliver(), Sent::Refused(_)));
    assert!(said.borrow()[0].contains("develop is protected"), "{said:?}");
    assert!(said.borrow()[0].contains("git push origin develop"), "{said:?}");

    // Сервера нет: ни отправка, ни забор не ждут и не падают без слов.
    git(&s.shop(), &["remote", "set-url", "origin", "../nowhere"]);
    assert!(matches!(deliver(), Sent::Refused(_)));
    assert!(said.borrow()[1].contains("не отправлена"), "{said:?}");
    assert!(Remote::of(&work).unwrap().unwrap().fetch(&["develop"]).is_err());

    git(&s.shop(), &["remote", "remove", "origin"]);
    assert!(matches!(deliver(), Sent::Refused(_)));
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
    let Request::Offered { url: offered, why } = ask(Some(url)) else {
        panic!("адрес назвал сам сервер")
    };
    assert!(offered == url && why.contains("gh"), "{offered}: {why}");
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
    assert_eq!(remote.push_tag("v1.0.0").unwrap(), Sent::Behind, "чужой выпуск не переписать");
}

#[test]
fn releases_of_others_are_seen() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    assert!(remote.tags().unwrap().is_empty());
    for tag in ["v1.0.0", "прочее"] {
        git(&s.other(), &["tag", "-a", "-m", tag, tag]);
    }
    git(&s.other(), &["push", "-q", "origin", "--tags"]);
    assert_eq!(remote.tags().unwrap().into_iter().collect::<Vec<_>>(), ["v1.0.0"]);
    assert_eq!(git(&s.shop(), &["tag"]), "v1.0.0", "тег теперь есть и здесь");
}

/// Свежая копия репозитория знает о `develop`, а самой ветки в ней нет.
#[test]
fn a_branch_that_is_only_on_the_server_starts_from_there() {
    let s = Stand::new();
    let work = s.work();
    let theirs = s.others("develop", "c.txt");
    git(&s.shop(), &["fetch", "-q"]);
    assert_eq!(remote::adopt(&work, "develop").unwrap(), None, "ветка уже есть");
    git(&s.shop(), &["branch", "-D", "develop"]);
    assert_eq!(remote::adopt(&work, "develop").unwrap().as_deref(), Some("origin/develop"));
    assert_eq!(git(&s.shop(), &["rev-parse", "develop"]), theirs);
    assert_eq!(remote::adopt(&work, "rel").unwrap(), None, "о ней не знает и сервер");
}
