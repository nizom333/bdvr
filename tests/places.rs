use std::fs;
use std::path::Path;
use std::process::Command;

use bdvr::model::Issue;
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
