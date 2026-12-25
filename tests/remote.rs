//! Разговор с сервером: настоящий git и голый репозиторий рядом вместо сервера.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use bdvr::bug::Secret;
use bdvr::flow::Flow;
use bdvr::leak::{Leak, Place};
use bdvr::remote::{self, Remote, Request, Sent};
use bdvr::words;
use bdvr::work::Work;
use sha2::{Digest, Sha256};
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
    let deliver = || remote::deliver(&work, &Flow::default(), &ours, "develop", &say).unwrap();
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

/// Ключ, какой выдаёт GitHub. Складывается при выполнении: целиком в файле его остановила бы эта же проверка.
fn key() -> String {
    ["gh", "p_", "q7Zt2Lm9Xc4Vb8Nk1Js6Hd3Gf5Rw0Ye2Ua7T"].concat()
}

/// Отправка не состоялась из-за похожего на ключ: где он нашёлся.
fn held(sent: Sent) -> Vec<String> {
    let Sent::Held(found) = sent else { panic!("{sent:?}") };
    let places: Vec<String> = found.iter().map(words::leak).collect();
    assert!(!places.concat().contains(&key()), "сам ключ не показывают: {places:?}");
    places
}

#[test]
fn a_branch_with_a_key_waits_for_the_person() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    git(&s.shop(), &["checkout", "-q", "develop"]);
    let before = s.there("develop");
    let tip = s.commit(&s.shop(), "pay.js", &format!("// оплата\nconst key = \"{}\"\n", key()));
    assert_eq!(held(remote.push(&tip, "develop").unwrap()), ["pay.js:2 (ключ известного вида)"]);
    assert_eq!(held(remote.share(&tip, "rel").unwrap()), ["pay.js:2 (ключ известного вида)"]);
    assert_eq!((s.there("develop"), s.there("rel")), (before, None));

    let said = std::cell::RefCell::new(Vec::new());
    let deliver = |flow: &Flow| {
        remote::deliver(&work, flow, &tip, "develop", &|text| said.borrow_mut().push(text.to_owned())).unwrap()
    };
    held(deliver(&Flow::default()));
    assert!(said.borrow()[0].contains("git push origin develop") && !said.borrow()[0].contains(&key()), "{said:?}");
    // Человек выключил проверку: решать ему.
    assert_eq!(deliver(&Flow { trusting: true, ..Flow::default() }), Sent::Done(None));
    assert_eq!(s.there("develop"), Some(tip));
}

/// На сервер уходит и история. Открыв файл, где ключа уже нет, человек решил бы, что тревога ложная.
#[test]
fn a_key_removed_by_a_later_commit_is_named_with_the_way_to_see_it() {
    let s = Stand::new();
    let work = s.work();
    let shop = s.shop();
    let line = |from: &str| format!("const key = \"{}\"\n", key().replace("q7Zt", from));
    fs::create_dir(shop.join("tests")).unwrap();
    s.commit(&shop, "old.js", &line("w5Hn"));
    let old = git(&shop, &["rev-parse", "HEAD:old.js"]);
    s.commit(&shop, "old.js", "// ключа больше нет\n");
    s.commit(&shop, "tests/a.js", &line("e8Jm"));
    // Ключ переехал: он есть и сейчас, а прежнее место уже ни о чём не говорит.
    s.commit(&shop, "was.js", &line("q7Zt"));
    fs::remove_file(shop.join("was.js")).unwrap();
    let tip = s.commit(&shop, "pay.js", &line("q7Zt"));
    let places = held(Remote::of(&work).unwrap().unwrap().push(&tip, "rel").unwrap());
    let gone = format!("потом убран, но остался в истории: git show {}", &old[..8]);
    // Придуманные ключи чаще всего лежат в тестах, поэтому они последние.
    let kind = "ключ известного вида";
    let want = [format!("pay.js:1 ({kind})"), format!("old.js:1 ({kind}; {gone})"), format!("tests/a.js:1 ({kind})")];
    assert_eq!(places, want);
    assert_eq!(git(&shop, &["show", &old[..8]]), line("w5Hn").trim(), "по этой команде ключ видно");
}

/// По этим словам очередь помнит, о чём уже звала: правка выше по файлу — не новость, а ещё один ключ — новость.
#[test]
fn a_call_about_a_key_changes_only_with_what_was_found() {
    let at = |path: &str, line| {
        let place = Place::File { path: path.into(), line, past: None };
        Leak { place, kind: Secret::Token }
    };
    let call = |found: &[Leak]| words::held_call("develop", found);
    let one = call(&[at("a.js", 1)]);
    assert_eq!(one, "ветка develop не отправлена на сервер: похоже, в ней есть ключ или пароль — a.js");
    assert_eq!(one, call(&[at("a.js", 7)]));
    assert_ne!(one, call(&[at("a.js", 1), at("a.js", 2)]));
    let many = ["a.js", "a.js", "b.js", "c.js", "d.js"].map(|path| at(path, 1));
    let said = call(&many);
    assert!(said.ends_with("ключ или пароль, мест: 5 — a.js, b.js, c.js и другие"), "{said}");
}

/// Ненастоящий ключ человек отправит сам, поэтому видеть он должен все места, а не первые.
#[test]
fn every_place_of_a_key_has_its_own_line() {
    let at = |n| Leak { place: Place::File { path: format!("{n}.js"), line: n, past: None }, kind: Secret::Token };
    let all: Vec<Leak> = (1..=25).map(at).collect();
    let said = words::held("rel", "origin", &all[..12]);
    assert_eq!(said.lines().filter(|line| line.starts_with("- ")).count(), 12, "{said}");
    let (branch, server, places) = words::held_branch(&said).unwrap();
    assert_eq!((branch, server, places.len(), places[11]), ("rel", "origin", 12, "12.js:12 (ключ известного вида)"));
    let long = words::held("rel", "origin", &all);
    assert!(long.contains("- 20.js:20 (ключ известного вида)\n- и ещё 5\nЕсли"), "{long}");
}

/// Иначе проект с таким ключом спрашивал бы о нём после каждой правки того же файла.
#[test]
fn a_key_the_server_already_has_holds_nothing() {
    let s = Stand::new();
    let (work, shop) = (s.work(), s.shop());
    let remote = Remote::of(&work).unwrap().unwrap();
    git(&shop, &["checkout", "-q", "develop"]);
    // Черту внутри ключа PHP пишет в JSON как `\/`, а хранилище ключей узнают по имени.
    let split = format!("{}\\/{}", &key()[4..20], &key()[20..]);
    fs::write(shop.join("app.json"), format!("{{\"client_secret\":\"{split}\"}}\n")).unwrap();
    fs::write(shop.join("cert.p12"), "\0\u{1}").unwrap();
    let first = s.commit(&shop, "pay.js", &format!("const key = \"{}\"\n", key()));
    assert_eq!(held(remote.push(&first, "develop").unwrap()).len(), 3);
    // Согласие человека — его собственная отправка.
    git(&shop, &["push", "-q", "origin", "develop"]);
    // Личные настройки человека меняют вид ответа `git grep`.
    for (name, value) in [("grep.lineNumber", "true"), ("grep.column", "true"), ("color.grep", "always")] {
        git(&shop, &["config", name, value]);
    }
    // Правка рядом и перенос в другой файл.
    fs::remove_file(shop.join("app.json")).unwrap();
    fs::write(shop.join("new.json"), format!("{{\"on\":1,\"client_secret\":\"{split}\"}}\n")).unwrap();
    let second = s.commit(&shop, "pay.js", &format!("const two = 2\nconst key = \"{}\"\n", key()));
    assert_eq!(remote.push(&second, "develop").unwrap(), Sent::Done(None));
    assert_eq!(remote.push(&second, "rel").unwrap(), Sent::Done(None));
    // Другой ключ рядом с прежним — новый.
    let other = key().replace("q7Zt", "w5Hn");
    let third = s.commit(&shop, "pay.js", &format!("const keys = [\"{}\", \"{other}\"]\n", key()));
    assert_eq!(held(remote.push(&third, "develop").unwrap()), ["pay.js:1 (ключ известного вида)"]);
}

/// В нынешних файлах сервера его нет, а в их прежних видах — есть: возврат удалённого и та же работа на другой ветке
/// ничего нового не выдают.
#[test]
fn a_key_from_the_history_of_the_server_holds_nothing() {
    let s = Stand::new();
    let (work, shop) = (s.work(), s.shop());
    let remote = Remote::of(&work).unwrap().unwrap();
    // Появился и убран внутри ветки задачи: в общей ветке его не было никогда.
    git(&shop, &["checkout", "-q", "-b", "task", "develop"]);
    fs::write(shop.join("cert.p12"), "\0\u{1}").unwrap();
    let with = s.commit(&shop, "pay.js", &format!("const key = \"{}\"\n", key()));
    fs::remove_file(shop.join("cert.p12")).unwrap();
    fs::remove_file(shop.join("pay.js")).unwrap();
    s.commit(&shop, "b.txt", "1\n");
    git(&shop, &["checkout", "-q", "develop"]);
    git(&shop, &["merge", "-q", "--no-ff", "-m", "слияние", "task"]);
    git(&shop, &["push", "-q", "origin", "develop"]);
    git(&shop, &["revert", "--no-edit", "task"]);
    let back = git(&shop, &["rev-parse", "HEAD"]);
    assert_eq!(remote.push(&back, "develop").unwrap(), Sent::Done(None));
    git(&shop, &["checkout", "-q", "main"]);
    git(&shop, &["cherry-pick", &with]);
    let picked = s.commit(&shop, "c.txt", "2\n");
    assert_eq!(remote.push(&picked, "main").unwrap(), Sent::Done(None));
}

/// Файл с данными: ключей в нём тысячи, а правка — одна строка.
#[test]
fn a_file_full_of_known_keys_is_compared_at_once() {
    let s = Stand::new();
    let (work, shop) = (s.work(), s.shop());
    let remote = Remote::of(&work).unwrap().unwrap();
    let rows: String =
        (0..20_000).map(|n| format!("{{\"token\":\"{:x}\"}}\n", Sha256::digest(n.to_string()))).collect();
    let first = s.commit(&shop, "data.json", &rows);
    assert!(held(remote.push(&first, "main").unwrap()).len() > 19_000);
    git(&shop, &["push", "-q", "origin", "main"]);
    let second = s.commit(&shop, "data.json", &format!("{rows}{{}}\n"));
    let started = Instant::now();
    assert_eq!(remote.push(&second, "main").unwrap(), Sent::Done(None));
    // То же через историю: файл убран и возвращён.
    fs::remove_file(shop.join("data.json")).unwrap();
    s.commit(&shop, "b.txt", "2\n");
    git(&shop, &["push", "-q", "origin", "main"]);
    let back = s.commit(&shop, "data.json", &rows);
    assert_eq!(remote.push(&back, "main").unwrap(), Sent::Done(None));
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
}

/// О вершинах сервера здесь могут и не знать: ветку там начал другой человек, и её ещё не забирали.
#[test]
fn a_server_with_only_unknown_branches_does_not_stop_the_search() {
    let s = Stand::new();
    let (work, shop) = (s.work(), s.shop());
    git(s.dir.path(), &["init", "-q", "--bare", "-b", "main", "new"]);
    git(&s.other(), &["checkout", "-q", "--orphan", "theirs"]);
    s.commit(&s.other(), "c.txt", "чужое\n");
    git(&s.other(), &["push", "-q", "../new", "theirs"]);
    git(&shop, &["remote", "set-url", "origin", "../new"]);
    let tip = s.commit(&shop, "pay.js", &format!("const key = \"{}\"\n", key()));
    let remote = Remote::of(&work).unwrap().unwrap();
    assert_eq!(held(remote.push(&tip, "main").unwrap()), ["pay.js:1 (ключ известного вида)"]);
}

/// Подмодуль — другой репозиторий, и бывает закрытым: лежащее в нём на этом сервере ещё не показано.
#[test]
fn a_key_from_a_submodule_is_new_for_this_server() {
    let s = Stand::new();
    let (work, shop) = (s.work(), s.shop());
    let line = format!("const key = \"{}\"\n", key());
    git(s.dir.path(), &["init", "-q", "-b", "main", "closed"]);
    s.named(&s.at("closed"));
    s.commit(&s.at("closed"), "pay.js", &line);
    git(&shop, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", "../closed", "sub"]);
    git(&shop, &["config", "submodule.recurse", "true"]);
    let first = s.commit(&shop, "b.txt", "2\n");
    let remote = Remote::of(&work).unwrap().unwrap();
    assert_eq!(remote.push(&first, "main").unwrap(), Sent::Done(None));
    let second = s.commit(&shop, "pay.js", &line);
    assert_eq!(held(remote.push(&second, "main").unwrap()), ["pay.js:1 (ключ известного вида)"]);
}

/// Папка проекта бывает частью репозитория, а отправляется он целиком.
#[test]
fn a_project_in_a_folder_of_the_repository_looks_at_all_of_it() {
    let s = Stand::new();
    let shop = s.shop();
    let line = format!("const key = \"{}\"\n", key());
    fs::create_dir(shop.join("api")).unwrap();
    s.commit(&shop, "api/a.txt", "1\n");
    let first = s.commit(&shop, "pay.js", &line);
    let work = Work { project: shop.join("api"), ..s.work() };
    let remote = Remote::of(&work).unwrap().unwrap();
    assert_eq!(held(remote.push(&first, "main").unwrap()), ["pay.js:1 (ключ известного вида)"]);
    git(&shop, &["push", "-q", "origin", "main"]);
    let second = s.commit(&shop, "pay.js", &format!("\n{line}"));
    assert_eq!(remote.push(&second, "main").unwrap(), Sent::Done(None));
    let moved = s.commit(&shop, "pay2.js", &format!("\n\n{line}"));
    assert_eq!(remote.push(&moved, "main").unwrap(), Sent::Done(None));
    // Убранное из файла в корне, а не в папке проекта.
    s.commit(&shop, "pay.js", "");
    let gone = s.commit(&shop, "pay2.js", "");
    assert_eq!(remote.push(&gone, "main").unwrap(), Sent::Done(None));
    let back = s.commit(&shop, "pay.js", &line);
    assert_eq!(remote.push(&back, "main").unwrap(), Sent::Done(None));
}

/// Забирать можно с одного сервера, а отправлять на другой, и на несколько сразу: ключ, давно лежащий на первом, для
/// остальных новый.
#[test]
fn every_address_the_branch_goes_to_is_asked() {
    for more in [&[][..], &["../server"]] {
        let s = Stand::new();
        let (work, shop) = (s.work(), s.shop());
        git(s.dir.path(), &["init", "-q", "--bare", "-b", "main", "public"]);
        let first = s.commit(&shop, "pay.js", &format!("const key = \"{}\"\n", key()));
        git(&shop, &["push", "-q", "origin", "main"]);
        for to in [more, &["../public"]].concat() {
            git(&shop, &["config", "--add", "remote.origin.pushurl", to]);
        }
        let remote = Remote::of(&work).unwrap().unwrap();
        let second = s.commit(&shop, "b.txt", "2\n");
        assert_eq!(held(remote.push(&second, "main").unwrap()), ["pay.js:1 (ключ известного вида)"]);
        assert_eq!(s.there("main"), Some(first), "ни на один");
        git(&shop, &["push", "-q", "origin", "main"]);
        let third = s.commit(&shop, "b.txt", "3\n");
        assert_eq!(remote.push(&third, "main").unwrap(), Sent::Done(None));
        assert_eq!(git(&s.at("public"), &["rev-parse", "main"]), third);
    }
}

#[test]
fn nothing_in_the_repository_hides_a_key() {
    let line = format!("const key = \"{}\"\n", key());
    let commit = |s: &Stand| s.commit(&s.shop(), "pay.js", &line);
    type Hide<'a> = (&'a str, &'a dyn Fn(&Stand) -> String, &'a str);
    let ways: [Hide; 6] = [
        (
            "атрибуты",
            &|s| {
                s.commit(&s.shop(), ".gitattributes", "* -diff -text export-ignore\n");
                commit(s)
            },
            "pay.js:1",
        ),
        (
            "подмена объекта",
            &|s| {
                let tip = commit(s);
                let clean = git(&s.shop(), &["rev-parse", "main:a.txt"]);
                git(&s.shop(), &["replace", &git(&s.shop(), &["rev-parse", "HEAD:pay.js"]), &clean]);
                tip
            },
            "pay.js:1",
        ),
        // Память git о сервере правит любой, у кого есть папка проекта.
        (
            "прежняя вершина",
            &|s| {
                let tip = commit(s);
                git(&s.shop(), &["update-ref", "refs/remotes/origin/main", &tip]);
                tip
            },
            "pay.js:1",
        ),
        (
            "правка внутри слияния",
            &|s| {
                git(&s.shop(), &["checkout", "-q", "-b", "side"]);
                s.commit(&s.shop(), "b.txt", "сбоку\n");
                git(&s.shop(), &["checkout", "-q", "main"]);
                s.commit(&s.shop(), "c.txt", "прямо\n");
                git(&s.shop(), &["merge", "-q", "--no-ff", "--no-commit", "side"]);
                commit(s)
            },
            "pay.js:1",
        ),
        ("двоичный файл", &|s| s.commit(&s.shop(), "app.bin", &format!("\0\u{1}\n\0{}\0", key())), "app.bin:2"),
        (
            "текст коммита",
            &|s| {
                git(&s.shop(), &["commit", "-q", "--allow-empty", "-m", &format!("Оплата\n\nпроверено с {}", key())]);
                git(&s.shop(), &["rev-parse", "HEAD"])
            },
            "текст коммита ",
        ),
    ];
    for (way, hide, place) in ways {
        let s = Stand::new();
        let tip = hide(&s);
        let work = s.work();
        let found = held(Remote::of(&work).unwrap().unwrap().push(&tip, "rel").unwrap());
        assert!(found.len() == 1 && found[0].starts_with(place), "{way}: {found:?}");
        assert_eq!(s.there("rel"), None, "{way}");
    }
}

/// Имена и содержимое бывают любыми: сбейся чтение на одном файле, следующие остались бы непрочитанными.
#[test]
fn odd_files_do_not_stop_the_reading() {
    let s = Stand::new();
    let shop = s.shop();
    for (name, body) in [("empty", ""), ("no end", "a"), ("two\nlines", "\n\n"), ("\"q\".txt", "blob 5\0ghp_\r\n")] {
        fs::write(shop.join(name), body).unwrap();
    }
    std::os::unix::fs::symlink("../нет/такого", shop.join("link")).unwrap();
    // Подмодуль: его коммита здесь нет.
    fs::create_dir(shop.join("sub")).unwrap();
    git(&shop, &["update-index", "--add", "--cacheinfo", &format!("160000,{},sub", "1".repeat(40))]);
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    let odd = s.commit(&shop, "z.txt", "чисто\n");
    assert!(git(&shop, &["ls-tree", "HEAD"]).contains("commit 1111"), "подмодуль в коммите");
    assert_eq!(remote.push(&odd, "odd").unwrap(), Sent::Done(None));

    fs::write(shop.join("two\nlines"), "ещё\n").unwrap();
    let tip = s.commit(&shop, "я и пробел.js", &format!("\n\n{}\n", key()));
    assert_eq!(held(remote.push(&tip, "rel").unwrap()), ["я и пробел.js:3 (ключ известного вида)"]);
}

/// Иначе человека попросили бы отправить ветку, которую сервер всё равно не примет.
#[test]
fn commits_of_others_are_named_before_a_key() {
    let s = Stand::new();
    let work = s.work();
    s.others("develop", "c.txt");
    git(&s.shop(), &["checkout", "-q", "develop"]);
    let ours = s.commit(&s.shop(), "pay.js", &format!("const key = \"{}\"\n", key()));
    assert_eq!(Remote::of(&work).unwrap().unwrap().push(&ours, "develop").unwrap(), Sent::Behind);
}

/// В тексте тега — названия задач, а их пишут люди.
#[test]
fn a_tag_with_a_key_in_its_text_stays_here() {
    let s = Stand::new();
    let work = s.work();
    let remote = Remote::of(&work).unwrap().unwrap();
    git(&s.shop(), &["tag", "-a", "-m", &format!("- 1: убрать {} из кода", key()), "v1.0.0", "main"]);
    assert_eq!(held(remote.push_tag("v1.0.0").unwrap()), ["текст тега (ключ известного вида)"]);
    assert!(!git(&s.at("server"), &["tag"]).contains("v1.0.0"));
}
