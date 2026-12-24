//! Перенос переписки законченной сессии из `projects` аккаунта.

use std::fs;

use bdvr::shelf;

#[test]
fn a_session_that_wrote_into_two_folders_moves_whole_and_back_into_none_on_a_taken_name() {
    let dir = tempfile::tempdir().unwrap();
    let (account, to) = (dir.path().join("account"), dir.path().join("journals"));
    let put = |folder: &str, name: &str, body: &str| {
        let path = account.join("projects").join(folder).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    put("a", "1111-x.jsonl", "раньше");
    put("b", "1111-x.jsonl", "позже");
    put("b", "1111-x/subagents/s.jsonl", "помощник");
    put("b", "11110-y.jsonl", "другая сессия");
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(account.join("projects/a/1111-x.jsonl"))
        .unwrap()
        .set_modified(earlier)
        .unwrap();
    let entries = shelf::entries(&account);
    let files = shelf::of(&entries, "1111");
    assert_eq!(files.len(), 3);

    // Занято только второе место: первое тоже не трогаем.
    fs::create_dir_all(to.join("a")).unwrap();
    fs::write(to.join("a/1111-x.jsonl"), "было").unwrap();
    let why = format!("{:#}", shelf::shelve(&files, &to).unwrap_err());
    assert!(why.contains("уже есть"), "{why}");
    assert!(files.iter().all(|f| f.exists()) && !to.join("1111-x.jsonl").exists());

    fs::remove_file(to.join("a/1111-x.jsonl")).unwrap();
    shelf::shelve(&files, &to).unwrap();
    let read = |path: &str| fs::read_to_string(to.join(path)).unwrap();
    assert_eq!(read("1111-x.jsonl"), "позже");
    assert_eq!(read("a/1111-x.jsonl"), "раньше");
    assert_eq!(read("1111-x/subagents/s.jsonl"), "помощник");
    assert!(files.iter().all(|f| !f.exists()) && account.join("projects/b/11110-y.jsonl").exists());
}
