//! Что окно первого запуска говорит о папке. Только читает: без нажатия в проект ничего не пишется.
use std::path::Path;

use crate::flow::{Flow, Template};
use crate::setup::{self, Finding, Level};
use crate::work::Work;
use crate::{claude, config};

#[derive(Debug, Clone, Default)]
pub struct Folder {
    pub there: bool,
    /// На чём написан проект, по файлам в его корне.
    pub stack: Option<&'static str>,
    /// Проверка слияния, если она на месте.
    pub gate: Option<String>,
    /// То, без чего очередь не начать.
    pub missing: Vec<Finding>,
    /// `None` — не git.
    pub branches: Option<Branches>,
}

#[derive(Debug, Clone)]
pub struct Branches {
    pub template: Option<&'static str>,
    /// Куда вливается готовое и есть ли такая ветка.
    pub main: String,
    pub found: bool,
    pub release: Option<String>,
    /// Последняя метка выпуска.
    pub tag: Option<String>,
}

impl Folder {
    pub fn ready(&self) -> bool {
        self.there && self.missing.is_empty()
    }
}

pub fn look(home: &Path, project: &Path) -> Folder {
    if !project.is_dir() {
        return Folder::default();
    }
    let account = claude::account_from_env(home).unwrap_or_else(|| home.join(".claude"));
    let report = setup::report(home, project, &account);
    let missing: Vec<Finding> = report.findings.into_iter().filter(|f| f.level == Level::Stop).collect();
    let gate = setup::gate(project);
    Folder { there: true, stack: stack(project), gate, missing, branches: branches(home, project) }
}

fn stack(project: &Path) -> Option<&'static str> {
    const MARKS: [(&str, &str); 7] = [
        ("artisan", "Laravel"),
        ("composer.json", "PHP"),
        ("Cargo.toml", "Rust"),
        ("go.mod", "Go"),
        ("pyproject.toml", "Python"),
        ("requirements.txt", "Python"),
        ("package.json", "Node"),
    ];
    MARKS.iter().find(|(file, _)| project.join(file).is_file()).map(|(_, name)| *name)
}

fn branches(home: &Path, project: &Path) -> Option<Branches> {
    let work = Work::at(project);
    let git = |args: &[&str]| work.git(project, args).ok();
    git(&["rev-parse", "--git-dir"])?;
    let flow = Flow::of(&config::layers(home, project).0);
    let main = flow.main().to_owned();
    let found = git(&["rev-parse", "--verify", "-q", &format!("refs/heads/{main}")]).is_some();
    let tags = git(&["tag", "--list", "v*", "--sort=-v:refname"]).unwrap_or_default();
    let tag = tags.lines().next().map(str::to_owned);
    let template = Template::now(&flow).map(|t| t.name);
    Some(Branches { template, main, found, release: flow.release, tag })
}
