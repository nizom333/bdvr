//! Проверки безопасности из журнала плагина `security-guidance`: строки — как у версии 2.0.27.

use std::fs;

use bdvr::security::Reviews;
use bdvr::words;
use tempfile::TempDir;

const ID: &str = "90d83a6c";

fn line(at: &str, session: &str, numbers: &str) -> String {
    format!(
        "[2026-12-24 {at}] Review usage: review=commit session={session}-916f-44c2-b779-1018c6829411 model=claude-opus-5-6 {numbers}\n"
    )
}

fn commit() -> String {
    line("01:06:49.382", ID, "calls=1 in=6 out=2225 cache_read=149167 cache_write=95872 est_cost_usd=0.5537")
}

/// Цены модели плагин не знает: в конце `~`.
fn stop() -> String {
    line("01:09:56.970", ID, "calls=1 in=4 out=774 cache_read=17391 cache_write=15218 est_cost_usd=0.0951~")
}

struct Account(TempDir);

impl Account {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("security")).unwrap();
        Self(dir)
    }

    fn log(&self, name: &str, text: &str) {
        fs::write(self.0.path().join("security").join(name), text).unwrap();
    }

    fn read(&self, reviews: &mut Reviews) -> (u32, u64, u64) {
        reviews.read(self.0.path(), ID);
        (reviews.count, reviews.tokens, reviews.micros)
    }
}

#[test]
fn counts_the_reviews_of_one_session() {
    let account = Account::new();
    let alien = line("01:07:00.000", "d2d9ee28", "calls=1 in=9 out=9 cache_read=9 cache_write=9 est_cost_usd=9.0000");
    account.log("log.txt.1", &commit());
    account.log("log.txt", &format!("[2026-12-24 01:07:01.000] Hook called\n{alien}{}", stop()));
    assert_eq!(account.read(&mut Reviews::default()), (2, 280_657, 648_800));
}

#[test]
fn a_review_is_counted_once_however_often_the_log_is_read_and_rotated() {
    let account = Account::new();
    let mut reviews = Reviews::default();
    account.log("log.txt", &commit());
    account.read(&mut reviews);
    assert_eq!(account.read(&mut reviews).0, 1, "та же строка второй раз");
    account.log("log.txt.1", &format!("{}{}", commit(), stop()));
    account.log("log.txt", "");
    assert_eq!(account.read(&mut reviews).0, 2, "журнал сменился: прежняя строка учтена, новая — ещё нет");
    fs::remove_file(account.0.path().join("security/log.txt.1")).unwrap();
    assert_eq!(account.read(&mut reviews), (2, 280_657, 648_800), "журнал стёрт, а счёт остался");
}

#[test]
fn without_the_plugin_or_with_unfamiliar_lines_nothing_is_counted() {
    let account = Account::new();
    let mut reviews = Reviews::default();
    assert_eq!(account.read(&mut reviews).0, 0, "журнала нет");
    let cut = commit().replace(" est_cost_usd=0.5537", "");
    let odd = commit().replace("in=6", "in=много");
    account.log("log.txt", &format!("{cut}{odd}[без конца\n\n] Review usage: \n"));
    assert_eq!(account.read(&mut reviews).0, 0, "вид строки незнаком");
    assert_eq!(words::security(&reviews, 1_000_000, None), None, "и лишней строки в расходе нет");
    reviews.read(account.0.path(), "");
    assert_eq!(reviews.count, 0, "сессия без номера чужих проверок не берёт");
}
