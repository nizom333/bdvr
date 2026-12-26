//! Замер старта сессии: сколько токенов в её начале, из каких частей и во что обошлось это узнать.
//! Один замер на `bdvr config measure` и на окно настроек; лежит на доске проекта.
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::claude::{self, Claude, Without};
use crate::settings::{self, Layer, Session};
use crate::{config, words, work};

/// Запись на доске о замерах старта.
const NOTE: &str = "measure";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    pub default: Option<u64>,
    /// Ключ → значение, с которым мерили, и токены.
    pub changed: BTreeMap<String, (String, u64)>,
    /// Нынешние настройки по частям; у замеров прежней сборки нет.
    #[serde(default)]
    pub now: Option<Now>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Now {
    pub total: u64,
    /// Вместе дают `total`.
    pub parts: Vec<(Part, u64)>,
    pub at: Timestamp,
    pub model: String,
    /// Во что обошёлся весь замер.
    pub dollars: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    /// Claude Code с Bash — всё, что не вычлось в остальные части.
    Base,
    Files,
    Memory,
    Rule,
}

/// Что убирают из начала, чтобы узнать цену части.
const PARTS: [(Part, Without); 3] =
    [(Part::Files, Without::Files), (Part::Memory, Without::Memory), (Part::Rule, Without::Rule)];

/// Ключи, от которых зависит начало сессии, отдельно от умолчаний: потолок сжатия на него не влияет.
pub fn on_start(session: &Session) -> [(&'static str, Session); 3] {
    let usual = Session::default();
    [
        ("session.mcp", Session { mcp: session.mcp, ..usual.clone() }),
        ("session.keep_plugins", Session { keep_plugins: session.keep_plugins.clone(), ..usual.clone() }),
        ("session.tests", Session { tests_later: session.tests_later, ..usual }),
    ]
}

/// Начинается ли сессия с тем же самым: прочие ключи на начало не влияют.
fn same_start(a: &Session, b: &Session) -> bool {
    on_start(a) == on_start(b)
}

/// Сколько платных сессий запустит замер с этими настройками.
pub fn runs(layers: &[Layer]) -> usize {
    let now = Session::of(layers);
    let usual = Session::default();
    let changed: Vec<Session> = on_start(&now).into_iter().map(|(_, s)| s).filter(|s| !same_start(s, &usual)).collect();
    let measured = same_start(&now, &usual) || changed.iter().any(|s| same_start(s, &now));
    1 + changed.len() + usize::from(!measured) + PARTS.len()
}

/// Прошлый замер проекта; его не было — пусто.
pub fn read(root: &Path, project: &Path) -> Result<Measured> {
    let main = work::main_folder(project);
    // Без доски замера не было, а заводить её ради показа незачем.
    if !Board::place(root, &main).exists() {
        return Ok(Measured::default());
    }
    Ok(Board::open(root, &main)?.note(NOTE)?.unwrap_or_default())
}

fn value_of(key: &str, layers: &[Layer]) -> Result<String> {
    let entry = settings::find(key).map_err(|why| anyhow!(why))?;
    Ok(words::shown(&settings::resolve(entry, layers).0))
}

/// По одной короткой сессии на умолчания, на каждый изменённый ключ и на каждую часть начала.
/// `said` — о каждой: что мерили, токены и доллары.
pub fn run(home: &Path, root: &Path, project: &Path, said: &mut dyn FnMut(&str, u64, f64)) -> Result<Measured> {
    let (layers, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let model = value_of("models.medium", &layers)?;
    let mut dollars = 0.;
    let mut one = |what: &str, session: Session, without: Option<Without>| -> Result<u64> {
        let claude = Claude {
            account: claude::account_from_env(home),
            home: home.to_owned(),
            project: project.to_owned(),
            in_place: false,
            marks: None,
            session,
            away: Vec::new(),
        };
        let (tokens, cost) = claude.start_size(&model, without)?;
        dollars += cost;
        said(what, tokens, cost);
        Ok(tokens)
    };
    let usual = one(words::MEASURE_DEFAULT, Session::default(), None)?;
    let now = Session::of(&layers);
    let mut total = same_start(&now, &Session::default()).then_some(usual);
    let mut measured = Measured { default: Some(usual), ..Measured::default() };
    for (key, session) in on_start(&now) {
        if session != Session::default() {
            let value = value_of(key, &layers)?;
            let same = same_start(&session, &now);
            let tokens = one(&format!("{key} {value}"), session, None)?;
            total = total.or(same.then_some(tokens));
            measured.changed.insert(key.to_owned(), (value, tokens));
        }
    }
    let total = match total {
        Some(total) => total,
        None => one(words::MEASURE_NOW, now.clone(), None)?,
    };
    let mut parts = Vec::new();
    let mut rest = total;
    for (part, without) in PARTS {
        let less = one(words::measure_without(without), now.clone(), Some(without))?;
        let size = total.saturating_sub(less).min(rest);
        rest -= size;
        parts.push((part, size));
    }
    parts.insert(0, (Part::Base, rest));
    measured.now = Some(Now { total, parts, at: Timestamp::now(), model, dollars });
    let main = work::main_folder(project);
    Board::open(root, &main).context("замер не записан")?.put(NOTE, &measured)?;
    Ok(measured)
}
