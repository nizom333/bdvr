//! Отпечатки приёмочных проверок.

use std::fs;

use bdvr::accept;
use tempfile::TempDir;

/// Проверки, записанные до отпечатков, получают их при первом чтении, а не считаются изменёнными.
/// Подложенная после этого и правленная — изменённые.
#[test]
fn checks_recorded_before_seals_are_sealed_once() {
    let home = TempDir::new().unwrap();
    let root = home.path().join("state/bdvr/accept");
    let project = home.path().join("shop");
    fs::create_dir_all(&project).unwrap();
    let dir = accept::dir(&root, &project, "shop-1");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("old.sh"), "# what: скидка\nexit 1\n").unwrap();

    let checks = accept::list(&root, &project, "shop-1").unwrap();
    assert!(!checks[0].changed(), "прежняя проверка работает и после установки");

    fs::write(dir.join("planted.sh"), "# what: подложена\nexit 0\n").unwrap();
    fs::write(dir.join("old.sh"), "# what: скидка\nexit 0\n").unwrap();
    let checks = accept::list(&root, &project, "shop-1").unwrap();
    let changed: Vec<_> = checks.iter().map(|c| (c.name.as_str(), c.changed())).collect();
    assert_eq!(changed, [("old", true), ("planted", true)]);
}
