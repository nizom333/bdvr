//! Откат одной влитой задачи: один коммит, который убирает её изменения и не трогает остальные.
//! `git revert` не годится: коммитов у задачи несколько, среди них бывают слияния общей ветки.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::accept;
use crate::environ;
use crate::finish::{self, CHECK, CHECK_TAIL, Flaw};
use crate::proc::{self, Cmd};
use crate::work::{self, Tips, Work};

/// Что задача принесла в общую ветку одним слиянием. У открытой заново их несколько.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// Вершина общей ветки до слияния: код остальных в ней уже есть.
    pub from: String,
    pub to: String,
    /// Коммит, который это слияние отменил.
    #[serde(default)]
    pub undone: Option<String>,
}

/// Запись доски: слияния задачи от старого к новому.
pub fn note(issue: &str) -> String {
    format!("spans {issue}")
}

/// Запись доски: слияние, которое очередь начала последним, — на случай, если её убьют раньше, чем она запишет само слияние.
pub fn going(issue: &str) -> String {
    format!("going {issue}")
}

/// Чем кончился откат. Ветка сдвинута, только если `Done`.
#[derive(Debug, PartialEq, Eq)]
pub enum Undo {
    Done {
        commit: String,
    },
    /// Более поздняя работа меняла те же строки.
    Conflict {
        files: String,
    },
    /// Без этой задачи проект не проходит свою проверку.
    Failed {
        code: Option<i32>,
        tail: String,
    },
}

pub struct Revert<'a> {
    /// Проект; общая ветка здесь ни при чём.
    pub work: &'a Work,
    /// Ветка, из которой убирают задачу.
    pub branch: &'a str,
    pub issue: &'a str,
    pub title: &'a str,
    /// Папка журналов задачи.
    pub logs: PathBuf,
    /// `checks.task_minutes`: срок проверки проекта.
    pub minutes: u32,
}

/// Ветка без работы задачи: её вершина, коммит поверх неё и какие слияния он убирает.
struct Undoing {
    tip: String,
    commit: String,
    left: Vec<usize>,
}

/// Собирает коммит отката, ветку не двигая. Ошибка внутри — файлы, где те же строки меняли позже.
fn cut(work: &Work, branch: &str, spans: &[Span], message: &str) -> Result<Result<Undoing, String>> {
    ensure!(work.has(branch)?, "нет ветки {branch}: назовите другую через --base");
    ensure!(
        !spans.is_empty(),
        "неизвестно, где начинается и кончается её работа: слияние не записано на доске этого проекта"
    );
    let tip = work.commit(branch)?;
    let mut left = Vec::new();
    let mut undone = None;
    for (i, span) in spans.iter().enumerate() {
        // Другая ветка могла отката не получить.
        if let Some(commit) = &span.undone
            && work.holds(commit, &tip)?
        {
            undone = Some(commit.clone());
        } else if work.holds(&span.to, &tip)? {
            left.push(i);
        }
    }
    if let Some(commit) = undone.filter(|_| left.is_empty()) {
        bail!("откат уже сделан: {commit}");
    }
    ensure!(!left.is_empty(), "её работа не влита в {branch}; влита в другую ветку — назовите её: --base ИМЯ");

    let mut now = tip.clone();
    for i in left.iter().rev() {
        match work.without(&now, &spans[*i].from, &spans[*i].to, message)? {
            Ok(commit) => now = commit,
            Err(files) => return Ok(Err(files)),
        }
    }
    // Промежуточные коммиты нужны были только для слияния: в ветку идёт один.
    let commit = work.squash(&tip, &now, message)?;
    ensure!(work.tree(&commit)? != work.tree(&tip)?, "её изменений в {branch} уже нет: откатывать нечего");
    Ok(Ok(Undoing { tip, commit, left }))
}

/// Соберётся ли откат в `branch`. Проверку проекта не запускает: о ней скажет сам откат.
/// Без согласованных настроек git — нет: слияние запустило бы команды из них.
pub fn possible(work: &Work, branch: &str, spans: &[Span]) -> bool {
    work.agreed.is_some() && cut(work, branch, spans, "Revert").is_ok_and(|cut| cut.is_ok())
}

impl Revert<'_> {
    /// Отказ — ошибка: в ветке и в `spans` тогда ничего не изменилось.
    pub fn run(&self, spans: &mut [Span], say: &dyn Fn(&str), undock: &dyn Fn(&Path) -> Result<()>) -> Result<Undo> {
        let (work, branch) = (self.work, self.branch);
        let message = format!("Revert {}: {}", self.issue, self.title);
        let Undoing { tip, commit, left } = match cut(work, branch, spans, &message)? {
            Ok(cut) => cut,
            Err(files) => return Ok(Undo::Conflict { files }),
        };
        // Не репозиторий сюда не дойдёт, а сверка нужна с тем, что было до чужого кода в проверке.
        let git = work::git_prints(&work.project)?;

        if let Some(failed) = self.check(&tip, &commit, say, undock)? {
            return Ok(failed);
        }
        let tips = Tips { task: commit.clone(), into: tip };
        let sure = || {
            let names = accept::differ(&git, &work::git_prints(&work.project)?);
            let error = crate::words::git_moved(&names);
            if names.is_empty() { Ok(()) } else { Err(Flaw::Failed { error }) }
        };
        match work.land(branch, &tips, &sure) {
            Ok(true) => {}
            Ok(false) => bail!("пока шла проверка, ветку {branch} сдвинули: повторите"),
            Err(Flaw::Failed { error }) => bail!(error),
            Err(flaw) => bail!(crate::words::flaw(&flaw)),
        }
        for i in left {
            spans[i].undone = Some(commit.clone());
        }
        Ok(Undo::Done { commit })
    }

    /// Проверка проекта на результате отката, в отдельной папке: файлы человека не при чём.
    /// Сам скрипт — из ветки до отката: задача могла его и ослабить, и починить.
    fn check(
        &self,
        tip: &str,
        commit: &str,
        say: &dyn Fn(&str),
        undock: &dyn Fn(&Path) -> Result<()>,
    ) -> Result<Option<Undo>> {
        let Some((_, script)) = self.work.project_file(tip, CHECK)? else {
            say(&format!("проверять нечем: в {} нет {CHECK}", self.branch));
            return Ok(None);
        };
        fs::create_dir_all(&self.logs).with_context(|| format!("не создать {}", self.logs.display()))?;
        let (file, log) = (self.logs.join("revert.sh"), self.logs.join("revert.log"));
        fs::write(&file, script).context("не записать проверку проекта")?;
        let at = self.work.lay(&format!("{}-revert", self.issue), commit, say)?;
        say("проверяю проект без этой задачи");
        let code = proc::logged(
            &Cmd {
                program: "sh".into(),
                args: vec![file.display().to_string()],
                only: Some(environ::added(&self.work.project)),
                env: vec![("BDV_INTO".into(), Some(self.branch.into()))],
                dir: at.clone(),
                timeout: finish::minutes(self.minutes),
            },
            &log,
        );
        if let Err(e) = undock(&at).and_then(|()| self.work.lift(&at, say)) {
            say(&format!("папка проверки осталась: {e:#}"));
        }
        let code = code?;
        Ok((code != Some(0)).then(|| Undo::Failed { code, tail: finish::tail(&log, CHECK_TAIL) }))
    }
}
