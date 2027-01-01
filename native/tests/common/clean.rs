//! Готовая «Уборка» вместо диска, git и модели: настоящие типы ядра из JSON макета.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use bdvr::clean::{Found, Item, Junk, Kept, Kind, Overview, Removed};
use bdvr::dolt::Lost;
use bdvr::leftovers::{Doubt, Report, Sort, Stale};
use bdvr::tidy::{self, Spot};
use bdvr_desk::clean::Seen;
use bdvr_native::state::Cleaner;

#[derive(serde::Deserialize, Default)]
pub struct Shot {
    project: String,
    auto: Vec<String>,
    every: u32,
    items: Vec<serde_json::Value>,
    kept: Vec<(String, String)>,
    doubt: Vec<(String, String, String, Option<u64>)>,
    stale: Vec<(String, usize, String)>,
    spots: Vec<serde_json::Value>,
    commits: BTreeMap<String, Vec<String>>,
}

fn kind(name: &str) -> Kind {
    Kind::ALL.into_iter().find(|k| k.key() == format!("clean.{name}")).expect("вид мусора")
}

fn text(v: &serde_json::Value) -> String {
    v.as_str().expect("строка").to_owned()
}

fn item(v: &serde_json::Value) -> Item {
    let (name, of) = v["junk"].as_object().and_then(|o| o.iter().next()).expect("что за мусор");
    let junk = match name.as_str() {
        "copy" => Junk::Branch { name: text(&of[0]), copy: Some(text(&of[1]).into()) },
        "branch" => Junk::Branch { name: text(of), copy: None },
        "log" => Junk::Log(text(of).into()),
        "server" => Junk::Server(Lost {
            pid: of[0].as_u64().expect("процесс") as u32,
            project: text(&of[1]).into(),
            memory: of[2].as_u64().expect("память"),
        }),
        "board" => Junk::Board { dir: text(&of[0]).into(), project: text(&of[1]).into() },
        other => panic!("нет такого мусора: {other}"),
    };
    Item { junk, size: v["size"].as_u64().expect("размер") }
}

fn spot(v: &serde_json::Value) -> Spot {
    let kinds = [tidy::Kind::Function, tidy::Kind::Repeat, tidy::Kind::Skipped, tidy::Kind::File, tidy::Kind::Hot];
    let names = ["function", "repeat", "skipped", "file", "hot"];
    let at = names.iter().position(|n| v["kind"] == *n).expect("вид места");
    let number = |name: &str| v[name].as_u64().expect("число") as usize;
    Spot {
        kind: kinds[at],
        paths: v["paths"].as_array().expect("пути").iter().map(text).collect(),
        name: text(&v["name"]),
        lines: v["lines"].as_array().expect("строки").iter().map(|l| l.as_u64().unwrap_or(1) as _).collect(),
        size: number("size") as _,
        commits: number("commits") as _,
    }
}

struct Now {
    auto: Vec<Kind>,
    items: Vec<Item>,
    spots: Vec<Spot>,
    asked: Vec<String>,
}

/// Помнит, о чём просили, и меняется от этого, как настоящая.
pub struct Ready {
    shot: Shot,
    now: Mutex<Now>,
}

impl Ready {
    pub fn new(shot: Shot) -> Self {
        let auto = shot.auto.iter().map(|n| kind(n)).collect();
        let items = shot.items.iter().map(item).collect();
        let spots = shot.spots.iter().map(spot).collect();
        Self { now: Mutex::new(Now { auto, items, spots, asked: Vec::new() }), shot }
    }

    pub fn asked(&self) -> Vec<String> {
        self.now.lock().expect("замок").asked.clone()
    }

    fn log(&self, said: String) -> std::sync::MutexGuard<'_, Now> {
        let mut now = self.now.lock().expect("замок");
        now.asked.push(said);
        now
    }
}

impl Cleaner for Ready {
    fn seen(&self) -> Result<Seen, String> {
        let now = self.now.lock().expect("замок");
        let kept = self.shot.kept.iter().map(|(k, why)| Kept { kind: Some(kind(k)), why: why.clone() });
        let found = Found { items: now.items.clone(), kept: kept.collect() };
        let sorts = [Sort::Untracked, Sort::Build, Sort::Log, Sort::Script, Sort::Document, Sort::Branch];
        let doubt = self.shot.doubt.iter().map(|(sort, what, why, size)| Doubt {
            sort: sorts.into_iter().find(|s| s.name() == sort).expect("вид спорного"),
            what: what.clone(),
            why: why.clone().leak(),
            size: *size,
        });
        let stale = self.shot.stale.iter().map(|(file, line, path)| Stale {
            file: file.clone(),
            line: *line,
            path: path.clone(),
        });
        let report = Report { doubt: doubt.collect(), stale: stale.collect() };
        Ok(Seen {
            project: self.shot.project.clone(),
            overview: Overview::new(&found, &report, &now.auto),
            found: found.items,
            spots: now.spots.clone(),
            every: self.shot.every,
        })
    }

    fn wipe(&self, items: &[Item]) -> Result<Removed, String> {
        let mut now = self.log(format!("wipe {}", items.len()));
        let freed = items.iter().map(|i| i.size).sum();
        now.items.retain(|i| !items.iter().any(|gone| gone.junk == i.junk));
        Ok(Removed { count: items.len(), freed, kept: vec!["ветка task/pay.1: занята".into()] })
    }

    fn auto(&self, kind: Kind, on: bool) -> Result<(), String> {
        let mut now = self.log(format!("auto {} {on}", kind.key()));
        now.auto.retain(|k| *k != kind);
        now.auto.extend(on.then_some(kind));
        Ok(())
    }

    fn record(&self, spots: &[Spot]) -> Result<Vec<String>, String> {
        let keys: Vec<String> = spots.iter().map(Spot::key).collect();
        let mut now = self.log(format!("record {}", keys.join(", ")));
        now.spots.retain(|s| !keys.contains(&s.key()));
        Ok((0..keys.len()).map(|i| format!("shop-{}", 90 + i)).collect())
    }

    fn hide(&self, spot: &Spot) -> Result<(), String> {
        let mut now = self.log(format!("hide {}", spot.key()));
        now.spots.retain(|s| s.key() != spot.key());
        Ok(())
    }

    fn search(&self) -> Result<Vec<String>, String> {
        drop(self.log("search".into()));
        Ok(vec!["заведена shop-95: Разобрать корзину".into()])
    }

    fn commits(&self, branch: &str) -> Result<Vec<String>, String> {
        drop(self.log(format!("commits {branch}")));
        Ok(self.shot.commits.get(branch).cloned().unwrap_or_default())
    }

    fn open(&self, path: &str, line: u32) -> Result<(), String> {
        drop(self.log(format!("open {path}:{line}")));
        Ok(())
    }

    fn located(&self, path: &str) -> PathBuf {
        PathBuf::from("/shop").join(path)
    }
}
