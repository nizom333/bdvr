//! Часы очереди: начать готовое самой, когда они настали, и прислать утренние итоги. Решает и начинает `bdvr wake`, здесь — только кого
//! спросить: своего расписания у системы нет, а программа со значком в строке меню и так открыта.

use std::path::Path;
use std::process::{Command, Stdio};

use bdvr::board::Board;
use bdvr::how::{self, How};
use bdvr::{config, hours};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::projects;

/// Будит проекты, чей час настал; `program` — `bdvr`. Отдаёт строки о тех, с кем не вышло.
pub fn step(home: &Path, program: &str) -> Vec<String> {
    let all = match projects::list(home, None) {
        Ok(all) => all,
        Err(e) => return vec![format!("проекты не прочитались: {e}")],
    };
    let due = all.into_iter().filter(|p| due(home, &p.path, Timestamp::now(), &TimeZone::system()));
    due.filter_map(|p| {
        let done = Command::new(program)
            .arg("-C")
            .arg(&p.path)
            .arg("wake")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match done {
            Ok(code) if code.success() => None,
            Ok(code) => Some(format!("{}: bdvr wake: {code}", p.path.display())),
            Err(e) => Some(format!("{}: bdvr wake: {e}", p.path.display())),
        }
    })
    .collect()
}

/// Стоит ли звать программу: настройки дешевле доски, поэтому раньше неё.
fn due(home: &Path, project: &Path, now: Timestamp, zone: &TimeZone) -> bool {
    let layers = config::layers(home, project).0;
    let turn = |last| hours::turn(&layers, last, now, zone).is_some();
    let morning = |last| hours::morning(&layers, last, now, zone).is_some();
    (turn(None) || morning(None))
        && Board::open(&home.join(".config/bdvr"), project)
            .and_then(|board| {
                let begun = board.note::<How>(how::KEY)?.is_some();
                Ok(begun && (turn(board.note(hours::WOKEN)?) || morning(board.note(hours::MORNING)?)))
            })
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_woken_once_in_its_hours() {
        let dir = std::env::temp_dir().join(format!("bdvr-wake-{}", std::process::id()));
        let (home, project) = (dir.join("home"), dir.join("shop"));
        std::fs::create_dir_all(home.join(".config/bdvr")).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let (utc, night) = (TimeZone::UTC, "2027-01-02T23:10:00Z".parse().unwrap());
        assert!(!due(&home, &project, night, &utc), "без расписания — как раньше");

        let person = r#"{"queue":{"hours":"23-9","auto_start":true}}"#;
        std::fs::write(home.join(".config/bdvr/config.json"), person).unwrap();
        let board = Board::open(&home.join(".config/bdvr"), &project).unwrap();
        assert!(!due(&home, &project, night, &utc), "человек очередь здесь ещё не запускал");
        board.put(how::KEY, &How::default()).unwrap();
        assert!(!due(&home, &project, "2027-01-02T20:00:00Z".parse().unwrap(), &utc));
        assert!(due(&home, &project, night, &utc));

        let since = "2027-01-02T23:00".parse::<jiff::civil::DateTime>().unwrap();
        board.put(hours::WOKEN, &since).unwrap();
        assert!(!due(&home, &project, night, &utc));

        let person = r#"{"queue":{"digest_at":"08:30"}}"#;
        std::fs::write(home.join(".config/bdvr/config.json"), person).unwrap();
        let morning = "2027-01-03T08:31:00Z".parse().unwrap();
        assert!(!due(&home, &project, night, &utc) && due(&home, &project, morning, &utc));
        board.put(hours::MORNING, &"2027-01-03".parse::<jiff::civil::Date>().unwrap()).unwrap();
        assert!(!due(&home, &project, morning, &utc), "итоги этого утра уже прислали");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
