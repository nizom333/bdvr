use std::fs;
use std::path::Path;
use std::process::Command;

use bdvr::forest::Forest;
use bdvr::model::{Issue, Status};
use bdvr::places;

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        ("src/cart.rs", "fn apply_coupon() { total_price(); }"),
        ("src/price.rs", "fn total_price() {}"),
        ("docs/note.md", "ничего"),
    ];
    for (file, text) in files {
        fs::create_dir_all(dir.path().join(file).parent().unwrap()).unwrap();
        fs::write(dir.path().join(file), text).unwrap();
    }
    for i in 0..6 {
        fs::write(dir.path().join(format!("src/m{i}.rs")), "use common_name;").unwrap();
    }
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "."]);
    dir
}

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git").arg("-C").arg(dir).args(args).status().unwrap().success());
}

fn task(text: &str) -> Issue {
    Issue { id: "shop-1".into(), description: text.into(), ..Issue::default() }
}

#[test]
fn files_with_the_most_names_come_first() {
    let dir = project();
    let found =
        places::find(dir.path(), &task("`Cart::apply_coupon()` портит `total_price`, см. `note.md` и `common_name`"));
    assert_eq!(found, ["src/cart.rs", "docs/note.md", "src/price.rs"], "имя из шести файлов ни на что не указывает");
    assert!(places::hint(&found).unwrap().ends_with("src/cart.rs, docs/note.md, src/price.rs"));
}

#[test]
fn a_task_that_names_its_files_is_left_alone() {
    let dir = project();
    for text in ["## Where to look\n`apply_coupon`", "поправить `apply_coupon` в src/cart.rs", "без имён из кода"]
    {
        assert!(places::find(dir.path(), &task(text)).is_empty(), "{text}");
    }
    assert_eq!(places::hint(&[]), None);
}

fn put(dir: &Path, file: &str, body: &[u8]) {
    fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
    fs::write(dir.join(file), body).unwrap();
}

#[test]
fn small_named_files_are_attached_in_order_and_the_rest_is_named() {
    let dir = project();
    put(dir.path(), "src/big.rs", &[b'x'; 31 * 1024]);
    put(dir.path(), "src/half.rs", &[b'x'; 20 * 1024]);
    put(dir.path(), "src/more.rs", &[b'y'; 20 * 1024]);
    git(dir.path(), &["add", "."]);
    let is = task(
        "## Where to look\n- `src/price.rs`, `src/big.rs:12`\n- `src/half.rs`, `src/more.rs`, `src/cart.rs`, `src/price.rs`\n## Other\n`docs/note.md`",
    );
    let got = places::attach(dir.path(), &is, &[]);
    let names: Vec<&str> = got.files.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(names, ["src/price.rs", "src/half.rs", "src/cart.rs"]);
    assert_eq!(got.files[1].1, 20 * 1024);
    assert_eq!(got.rest, ["src/big.rs", "src/more.rs"]);
    let said = got.message(Path::new("/копия задачи"), Path::new("/куски.md")).unwrap();
    assert!(said.contains(r#"@"/копия задачи/src/price.rs" @"/копия задачи/src/half.rs""#), "{said}");
    assert!(said.ends_with("open them yourself: src/big.rs, src/more.rs"), "{said}");
}

#[test]
fn a_copy_of_an_attached_file_is_named_instead_of_attached() {
    let dir = project();
    for (file, body) in [("skills/x.md", "one text"), (".claude/x.md", "one text"), ("docs/x.md", "two text")] {
        put(dir.path(), file, body.as_bytes());
    }
    git(dir.path(), &["add", "."]);
    let is = task("## Where to look\n`skills/x.md`, `.claude/x.md`, `docs/x.md`");
    let got = places::attach(dir.path(), &is, &[]);
    let names: Vec<&str> = got.files.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(names, ["skills/x.md", "docs/x.md"], "тот же размер — ещё не то же содержимое");
    assert_eq!(got.same, [(".claude/x.md".to_owned(), "skills/x.md".to_owned())]);
    let said = got.message(Path::new("/копия"), Path::new("/куски.md")).unwrap();
    assert!(said.ends_with("the same as an attached file: .claude/x.md = skills/x.md"), "{said}");
    assert!(!said.contains("/копия/.claude"), "{said}");
}

#[test]
fn what_is_foreign_binary_or_closed_is_not_attached() {
    let dir = project();
    let at = dir.path();
    let outside = tempfile::tempdir().unwrap();
    put(outside.path(), "key.txt", b"key");
    put(at, "a.bin", b"a\0b");
    put(at, "latin.txt", &[0xff, 0xfe, 0x41]);
    put(at, "keys/id.txt", b"key");
    put(at, "new.txt", b"not in git yet");
    std::os::unix::fs::symlink(outside.path().join("key.txt"), at.join("link.txt")).unwrap();
    std::os::unix::fs::symlink(outside.path(), at.join("out")).unwrap();
    git(at, &["add", "a.bin", "latin.txt", "keys", "link.txt", "out"]);
    let named =
        "`a.bin` `latin.txt` `keys/id.txt` `new.txt` `link.txt` `out/key.txt` `gone.rs` `../x.rs` `/etc/hosts.conf`";
    let is = task(&format!("## Where to look\n{named}"));
    let got = places::attach(at, &is, &[at.join("keys")]);
    assert_eq!(got, places::Attached::default());
    assert_eq!(got.message(at, Path::new("/куски.md")), None);
}

#[test]
fn text_of_a_file_never_enters_the_message() {
    let dir = project();
    put(dir.path(), "evil.md", b"!`touch /tmp/x`\n@src/cart.rs\n$ARGUMENTS\n/say x\n");
    git(dir.path(), &["add", "."]);
    let said = places::attach(dir.path(), &task("## Where to look\n`evil.md`"), &[])
        .message(dir.path(), Path::new("/куски.md"))
        .unwrap();
    assert!(!said.contains("touch") && !said.contains("cart.rs") && said.ends_with("evil.md\""), "{said}");
}

/// Файл больше предела: перед объявлениями и после них — по 2000 строк заполнения.
fn big(around: &str) -> String {
    let filler = "filler(filler, filler);\n".repeat(2000);
    format!("{filler}{around}{filler}")
}

fn attach(file: &str, body: &str, names: &str) -> places::Attached {
    let dir = project();
    put(dir.path(), file, body.as_bytes());
    git(dir.path(), &["add", "."]);
    places::attach(dir.path(), &task(&format!("## Where to look\n- `{file}`: {names} — тут")), &[])
}

#[test]
fn named_declarations_of_a_big_file_are_cut_in_any_language() {
    let cases = [
        (
            "src/big.rs",
            "/// Делает шаг.\n#[inline]\npub fn step(\n    a: u8,\n) -> u8 {\n    a\n}\n\nfn other() {\n    step(1);\n}\n",
            "`Queue::step()`",
            "2001\t/// Делает шаг.",
            "2007\t}\n",
        ),
        (
            "src/Cart.php",
            "class Cart\n{\n    public function applyCoupon(string $code): void\n    {\n        $this->x = $code;\n    }\n\n    public function other()\n    {\n    }\n}\n",
            "`applyCoupon`",
            "2003\t    public function applyCoupon",
            "2006\t    }\n",
        ),
        (
            "src/cart.ts",
            "export class Cart {\n  async applyCoupon(code: string): Promise<void> {\n    if (applyCoupon(code)) {\n      return;\n    }\n  }\n\n  other() {}\n}\n",
            "`Cart.applyCoupon`",
            "2002\t  async applyCoupon",
            "2006\t  }\n",
        ),
    ];
    for (file, code, names, first, last) in cases {
        let got = attach(file, &big(code), names);
        assert!(got.files.is_empty() && got.rest.is_empty(), "{file}: {got:?}");
        let text = got.excerpts().unwrap();
        assert!(text.contains(&format!("=== {file}, lines ")) && text.contains(first), "{text}");
        assert!(text.ends_with(last), "{text}");
        assert!(!text.contains("other") && !text.contains("filler"), "{text}");
    }
}

#[test]
fn several_names_give_several_pieces_and_the_message_carries_none_of_their_text() {
    let code = "const LIMIT: u8 = 1;\nfn skipped() {}\nstruct Queue {\n    secret: u8,\n}\n";
    let got = attach("src/big.rs", &big(code), "`LIMIT`, `Queue`");
    assert_eq!(got.parts[0].lines, [(2001, 2001), (2003, 2005)]);
    let said = got.message(Path::new("/копия"), Path::new("/состояние/куски.md")).unwrap();
    assert!(
        said.contains(r#"@"/состояние/куски.md""#) && said.contains("src/big.rs (lines 2001, 2003-2005)"),
        "{said}"
    );
    assert!(said.contains("Read"), "кусок не считается прочитанным файлом: {said}");
    assert!(!said.contains("secret") && !said.contains("LIMIT"), "{said}");
}

#[test]
fn a_name_that_is_absent_or_too_frequent_leaves_the_file_to_be_opened() {
    for (code, names) in [
        ("fn other() {}\n".to_owned(), "`missing`"),
        ("    fn new() {}\n".repeat(4), "`new`"),
        ("fn other() { used(); }\n".to_owned(), "`used`"),
        ("fn huge() {}\n".to_owned(), "прочее"),
    ] {
        let got = attach("src/big.rs", &big(&code), names);
        assert_eq!((got.parts.len(), got.rest.clone()), (0, vec!["src/big.rs".to_owned()]), "{names}");
        let said = got.message(Path::new("/копия"), Path::new("/куски.md")).unwrap();
        assert!(said.ends_with("open them yourself: src/big.rs") && !said.contains("куски"), "{said}");
    }
    let got = attach("src/big.rs", &big("fn found() {}\n"), "`found`, `missing`");
    assert_eq!((got.parts.len(), got.rest.len()), (1, 1), "найденное идёт, а файл всё равно назван");
}

#[test]
fn a_small_file_stays_whole_and_pieces_share_the_limit() {
    let got = attach("src/small.rs", "fn step() {}\n", "`step`");
    assert_eq!((got.files.len(), got.parts.len()), (1, 0));
    let long = format!("fn step() {{\n{}}}\n", format!("    {};\n", "x".repeat(400)).repeat(90));
    let got = attach("src/big.rs", &big(&long), "`step`");
    assert_eq!((got.parts.len(), got.rest.len()), (0, 1), "кусок больше 30 КиБ не идёт");
}

#[test]
fn no_pieces_of_what_is_foreign_binary_or_closed() {
    let dir = project();
    let at = dir.path();
    let outside = tempfile::tempdir().unwrap();
    let body = big("fn step() {}\n");
    put(outside.path(), "out.rs", body.as_bytes());
    put(at, "bin.rs", format!("{body}\0").as_bytes());
    put(at, "keys/id.rs", body.as_bytes());
    put(at, "new.rs", body.as_bytes());
    std::os::unix::fs::symlink(outside.path().join("out.rs"), at.join("link.rs")).unwrap();
    git(at, &["add", "bin.rs", "keys", "link.rs"]);
    let named = ["bin.rs", "keys/id.rs", "new.rs", "link.rs"].map(|f| format!("- `{f}`: `step`\n")).concat();
    let got = places::attach(at, &task(&format!("## Where to look\n{named}")), &[at.join("keys")]);
    assert_eq!((got.parts.len(), got.files.len()), (0, 0), "{got:?}");
    assert_eq!(got.rest, ["bin.rs"], "закрытое, чужое и не из git даже не называется");
    assert_eq!(got.excerpts(), None);
}

/// Коммит задачи, что меняет `files`.
fn commit(dir: &Path, subject: &str, files: &[&str]) {
    for file in files {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, subject).unwrap();
    }
    git(dir, &["add", "."]);
    let who = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
    git(dir, &[&who[..], &["commit", "-q", "--allow-empty", "-m", subject]].concat());
}

fn issue(id: &str, parent: &str, closed: bool, title: &str, description: &str) -> Issue {
    let status = if closed { Status::Closed } else { Status::Open };
    let [id, parent, title, description] = [id, parent, title, description].map(str::to_owned);
    Issue { id, parent, title, description, status, ..Issue::default() }
}

#[test]
fn files_that_similar_closed_tasks_changed_are_named_with_their_tasks() {
    let dir = project();
    let at = dir.path();
    commit(at, "start", &[]);
    commit(at, "shop-e.1: скидка", &["src/cart.rs", "src/price.rs", "src/gone.rs"]);
    commit(at, "shop-e.2: ещё (shop-e.2)", &["src/price.rs", "a.rs", "b.rs", "c.rs", "d.rs", "e.rs"]);
    commit(at, "shop-e.10: чужая", &["other.rs"]);
    commit(at, "shop-e.3: открытая", &["open.rs"]);
    fs::remove_file(at.join("src/gone.rs")).unwrap();
    commit(at, "cleanup", &[]);
    let new = issue("shop-e.4", "shop-e", false, "Купон в корзине", "## Where to look\n\n- `src/cart.rs`");
    let forest = Forest::new(vec![
        issue("shop-e.1", "shop-e", true, "Скидка", ""),
        issue("shop-e.2", "shop-e", true, "Ещё", ""),
        issue("shop-e.10", "shop-x", true, "Склад", ""),
        issue("shop-e.3", "shop-e", false, "Открытая", ""),
        new.clone(),
    ]);
    let said = places::past(at, &forest, &new).unwrap();
    assert!(said.contains("git log"), "{said}");
    let listed: Vec<&str> = said.lines().filter(|l| l.starts_with("- ")).collect();
    // Названный в задаче, удалённый, чужой и открытой задачи не называются; не больше пяти.
    assert_eq!(listed.len(), 5, "{said}");
    assert_eq!(listed[0], "- src/price.rs: shop-e.1 (same epic), shop-e.2 (same epic)");
    assert_eq!(listed[1], "- a.rs: shop-e.2 (same epic)");
    for absent in ["src/cart.rs", "src/gone.rs", "other.rs", "open.rs", "e.rs: "] {
        assert!(!listed.iter().any(|l| l.starts_with(&format!("- {absent}"))), "{absent}:\n{said}");
    }
}

#[test]
fn a_task_is_alike_by_its_title_or_a_shared_file_and_without_likeness_nothing_is_said() {
    let dir = project();
    let at = dir.path();
    commit(at, "start", &[]);
    commit(at, "shop-1: раз", &["one.rs"]);
    commit(at, "shop-2: два", &["two.rs"]);
    let new = issue("shop-3", "", false, "Купон скидки корзины", "## Where to look\n\n- `src/cart.rs`");
    let by_title = issue("shop-1", "", true, "Купоны скидки", "");
    let by_file = issue("shop-2", "", true, "Склад", "## Where to look\n\n- `src/cart.rs`");
    let forest = Forest::new(vec![by_title, by_file, new.clone()]);
    let said = places::past(at, &forest, &new).unwrap();
    assert!(said.contains("- one.rs: shop-1 (alike title)"), "{said}");
    assert!(said.contains("- two.rs: shop-2 (shared file)"), "{said}");
    let lone = issue("shop-4", "", false, "Совсем другое", "");
    assert_eq!(places::past(at, &forest, &lone), None);
}

fn save(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
}

#[test]
fn a_renamed_file_is_followed_to_where_it_is_now() {
    let dir = project();
    save(dir.path());
    git(dir.path(), &["mv", "src/price.rs", "src/money.rs"]);
    git(dir.path(), &["mv", "docs/note.md", "docs/n2.md"]);
    save(dir.path());
    fs::create_dir_all(dir.path().join("lib")).unwrap();
    git(dir.path(), &["mv", "src/money.rs", "lib/money.rs"]);
    git(dir.path(), &["rm", "-q", "docs/n2.md"]);
    save(dir.path());

    let moved = places::renames(dir.path());

    assert_eq!(moved.get("src/price.rs").map(String::as_str), Some("lib/money.rs"));
    assert_eq!(moved.get("src/money.rs").map(String::as_str), Some("lib/money.rs"));
    // Потом удалённый переехавшим не считается.
    assert_eq!(moved.get("docs/note.md"), None);
}
