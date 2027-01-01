//! Готовые «Итоги» вместо доски: настоящие типы ядра из JSON макета.
use std::sync::Mutex;

use bdvr::decided::{Back, Shown, What};
use bdvr::digest::{Digest, Lines, Merged, Share, Spent, Stint, Tries, Week, Whole};
use bdvr::spans::Phase;
use bdvr::study::Purpose;
use bdvr_desk::act::{self, Act};
use bdvr_desk::digest::{Does, Night, Todo};
use bdvr_native::state::Digester;
use jiff::{Timestamp, ToSpan};
use serde_json::Value;

#[derive(serde::Deserialize, Default, Clone)]
pub struct Shot(Value);

fn text(v: &Value) -> String {
    v.as_str().expect("строка").to_owned()
}

fn time(v: &Value) -> Timestamp {
    text(v).parse().expect("время")
}

fn number(v: &Value) -> u64 {
    v.as_u64().expect("число")
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().expect("список").iter()
}

fn stint(v: &Value) -> Stint {
    let phase: Phase = serde_json::from_value(v["phase"].clone()).expect("фаза");
    let (issue, title) = (text(&v["issue"]), text(&v["title"]));
    Stint { issue, title, whole: false, phase, from: time(&v["from"]), to: time(&v["to"]) }
}

fn merged(v: &Value) -> Merged {
    Merged {
        issue: text(&v["issue"]),
        title: text(&v["title"]),
        at: time(&v["at"]),
        seconds: number(&v["seconds"]),
        reverted: false,
        lines: Some(Lines { added: number(&v["added"]), removed: number(&v["removed"]) }),
    }
}

fn decided(v: &Value) -> Shown {
    let issue = v["issue"].as_str().map(str::to_owned);
    let what = match v["back"].as_str() {
        Some("revert") => Some(What::Revert),
        Some("answer") => Some(What::Answer),
        Some("flaky") => Some(What::Flaky),
        _ => None,
    };
    let back = what.map(|what| Back {
        what,
        issue: issue.clone().unwrap_or_default(),
        base: Some("develop".into()),
        command: String::new(),
    });
    Shown {
        at: time(&v["at"]),
        issue,
        title: text(&v["title"]),
        case: text(&v["case"]).leak(),
        what: text(&v["what"]),
        why: text(&v["why"]),
        back: back.into_iter().collect(),
    }
}

pub fn todo(v: &Value) -> Todo {
    let issue = text(&v["issue"]);
    let since = Timestamp::UNIX_EPOCH;
    let act = match v["does"].as_str() {
        Some("land") => Some((Does::Land, Act::Land { issue: issue.clone(), tip: "abc".into(), since: None })),
        Some("done") => Some((Does::Done, Act::Submit { issue: issue.clone() })),
        Some("retry") => Some((Does::Retry, Act::Retry { issue: issue.clone(), since })),
        _ => None,
    };
    Todo {
        issue: Some(issue),
        title: text(&v["title"]),
        text: text(&v["text"]),
        options: v["options"].as_array().map_or_else(Vec::new, |o| o.iter().map(text).collect()),
        answers: v["answers"].as_bool().unwrap_or(false),
        command: v["command"].as_str().map(str::to_owned),
        act,
        unread: 0,
    }
}

fn night(v: &Value) -> Night {
    let share = |v: &Value| {
        let purpose: Purpose = serde_json::from_value(v[0].clone()).expect("на что");
        Share { purpose, tokens: 0, permille: number(&v[1]) }
    };
    let landed = &v["landed"];
    let digest = Digest {
        since: time(&v["since"]),
        until: time(&v["until"]),
        merged: list(&v["merged"]).map(merged).collect(),
        landed: vec![Whole {
            name: text(&landed["name"]),
            title: text(&landed["title"]),
            at: time(&landed["at"]),
            base: text(&landed["base"]),
        }],
        places: list(&v["places"]).map(|lane| list(lane).map(stint).collect()).collect(),
        waited: list(&v["waited"]).map(stint).collect(),
        decided: list(&v["decided"]).map(decided).collect(),
        first_try: Some(Tries { first: number(&v["first_try"][0]) as usize, of: number(&v["first_try"][1]) as usize }),
        spent: Spent { tokens: number(&v["tokens"]), micros: number(&v["micros"]), ..Spent::default() },
        week: Some(Week { from: number(&v["week"][0]) as u32, to: number(&v["week"][1]) as u32 }),
        purposes: list(&v["purposes"]).map(share).collect(),
        ..Digest::default()
    };
    Night { digest, todo: list(&v["todo"]).map(todo).collect() }
}

/// Неделя: те же задачи, разложенные по дням.
fn week(mut night: Night) -> Night {
    let digest = &mut night.digest;
    digest.since = digest.since.checked_sub((6 * 24).hours()).expect("неделя назад");
    for (at, one) in digest.merged.iter_mut().enumerate() {
        one.at = one.at.checked_sub((24 * (at as i64 % 5)).hours()).expect("день");
    }
    night
}

struct Now {
    night: Night,
    asked: Vec<String>,
}

/// Помнит, о чём просили, и меняется от этого, как настоящая.
pub struct Ready {
    now: Mutex<Now>,
}

impl Ready {
    pub fn new(shot: Shot) -> Self {
        Self::of(night(&shot.0))
    }

    pub fn of(night: Night) -> Self {
        Self { now: Mutex::new(Now { night, asked: Vec::new() }) }
    }

    pub fn asked(&self) -> Vec<String> {
        self.now.lock().expect("замок").asked.clone()
    }
}

impl Digester for Ready {
    fn night(&self, whole_week: bool) -> Result<Night, String> {
        let night = self.now.lock().expect("замок").night.clone();
        Ok(if whole_week { week(night) } else { night })
    }

    fn act(&self, act: Act) -> act::Result<()> {
        let mut now = self.now.lock().expect("замок");
        let (said, issue) = match act {
            Act::Land { issue, .. } => ("land", issue),
            Act::Submit { issue } => ("submit", issue),
            Act::Retry { issue, .. } => ("retry", issue),
            Act::Answer { issue, text } => {
                now.asked.push(format!("answer {issue} {text}"));
                now.night.todo.retain(|t| t.issue.as_ref() != Some(&issue));
                return Ok(());
            }
            _ => ("other", String::new()),
        };
        now.asked.push(format!("{said} {issue}"));
        now.night.todo.retain(|t| t.issue.as_ref() != Some(&issue));
        Ok(())
    }

    fn back(&self, backs: &[Back]) -> act::Result<()> {
        let mut now = self.now.lock().expect("замок");
        now.asked.extend(backs.iter().map(|b| format!("back {:?} {}", b.what, b.issue)));
        Ok(())
    }
}
