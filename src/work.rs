//! Ветка и рабочая копия задачи: создать, довести до общей ветки, убрать за собой. Всё, что
//! здесь делает git, раньше делали сессии — за токены и с ошибками.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use crate::accept::{self, Prints};
use crate::dolt;
use crate::dotdir;
use crate::finish::{self, Flaw};
use crate::guard::{self, Pair};
use crate::kinds::Touched;
use crate::proc::{self, Cmd, Done};
use crate::rules;
use crate::scripts::{
    GUARD, Link, Watch, among_skills, build_file, calls_build, command_words, declares_hooks, flow_skill, fold, folder,
    follow, frontmatter_commands, just_imports, make_includes, matches, pattern, runs_by_itself, script_path,
    settings_commands, skill_md, under, unresolved,
};
use crate::study::is_test;
use crate::{ending, words};

/// Столько строк общего предка между правками двух задач — ещё одно место.
const NEAR: usize = 3;

/// Слова, с которых блок в скобках начинается не как функция.
const BLOCKS: [&str; 12] =
    ["if", "for", "foreach", "while", "switch", "catch", "match", "else", "return", "using", "lock", "synchronized"];

/// Папки зависимостей: в git их нет, и каждая сессия ставила бы их заново.
pub(crate) const DEPS: [&str; 2] = ["vendor", "node_modules"];

/// Папки сборки и кеша: в копию не идут, даже если их назвал `.worktreeinclude`. Готовую сборку приносит
/// `session.build`.
pub(crate) const BUILT: [&str; 5] = ["target", "dist", "build", ".cache", "coverage"];

/// Знаки того, что тест пропущен, а не починен.
const SKIPS: [&str; 15] = [
    "markTestSkipped",
    "markTestIncomplete",
    "->todo(",
    ".todo(",
    "->only(",
    ".only(",
    ".skip.each(",
    "t.Skip(",
    "t.Skipf(",
    "t.SkipNow(",
    "self.skipTest(",
    "#[ignore",
    "@pytest.mark.skip",
    "@pytest.mark.xfail",
    "@Disabled",
];

/// То же, но отдельным словом: `xit(` есть и в `exit(`, `fit(` — в `profit(`.
const SKIP_WORDS: [&str; 5] = ["xit(", "xtest(", "xdescribe(", "fit(", "fdescribe("];

/// Пропуск теста, если за скобкой — причина или тело, а не число: `->skip(10)` у запроса к базе
/// и `.skip(1)` у списка тест не выключают.
const SKIP_CALLS: [&str; 2] = ["->skip(", ".skip("];

/// Начало строки, которое объявляет тест: Jest и Pest, PHPUnit, Rust, Go, Python, Swift, JUnit.
const DECLARES: [&str; 13] = [
    "it(",
    "test(",
    "it.each",
    "test.each",
    "#[test]",
    "#[tokio::test",
    "#[Test]",
    "@Test",
    "func Test",
    "func test",
    "def test_",
    "async def test_",
    "public function test",
];

/// Сколько байт изменений показывать из одного файла и всего: длиннее бывают списки версий и
/// созданные программой файлы.
const FILE_MAX: usize = 60_000;
const DIFF_MAX: usize = 400_000;

/// Запись доски: хуки и настройки git, с которыми согласился человек (`git_prints`). Одна на проект и
/// живёт между запусками: своя у каждой задачи приняла бы за норму то, что подложила предыдущая.
pub const GIT: &str = "git";

/// Проект и его общая ветка.
#[derive(Debug, Clone)]
pub struct Work {
    pub project: PathBuf,
    /// Общая ветка спецификации или группы: сюда вливаются готовые задачи.
    pub into: String,
    /// Основная ветка: от неё начинается общая и в неё же вливается готовая. `None` — такой нет.
    pub base: Option<String>,
    /// Настройки git, с которыми согласился человек (`git_prints`): фильтры и драйверы слияния не
    /// из них команды очереди не выполняют. `None` — отпечатка ещё не снимали.
    pub agreed: Option<Arc<Prints>>,
    /// Папки готовой сборки, с которыми копия начинается: `session.build`.
    pub build: Vec<String>,
}

/// Коммиты задачи и общей ветки: сливается ровно то, что проверено, даже если ветки сдвинут.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tips {
    pub task: String,
    pub into: String,
}

/// Что прежняя сессия оставила в ветке задачи; обе строки пусты — никто не начинал.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Left {
    /// Коммиты поверх общей ветки, новые первыми: `git log --oneline`.
    pub commits: String,
    /// Незакоммиченное: `git status --porcelain`.
    pub changes: String,
}

/// Чужие коммиты, что попали бы в основную ветку (`Work::strays`).
pub struct Stray {
    /// Коммит, от которого начата общая ветка.
    pub fork: String,
    pub commits: String,
    /// Сама общая ветка, если она их несёт.
    pub shared: Option<Carrier>,
    /// Ветки задач, что несут их.
    pub tasks: Vec<Carrier>,
}

/// Ветка с чужими коммитами.
pub struct Carrier {
    pub branch: String,
    /// Рабочая копия, где она открыта, или место, где её открыть.
    pub at: PathBuf,
    pub open: bool,
}

/// Что принесло в общую ветку одно слияние очереди: коммит до него и после.
pub type Range = (String, String);

/// То, на что нужно слово человека.
pub struct Cut {
    /// Строка для человека: по ней и сверяется согласие.
    pub line: String,
    /// Путь, если это файл настроек. Из строки его не вынуть: в строку о тесте попадает код задачи.
    pub settings: Option<String>,
    /// Может принять и очередь (`queue.accept_changes`): убранный или пропущенный тест и скилл
    /// самой очереди без хуков. Всё, что выполняет команды или решает, чем проверять, — нет.
    pub free: bool,
}

impl Cut {
    fn test(line: String) -> Self {
        Self { line, settings: None, free: true }
    }
}

/// Готовая сборка, которую копия заберёт, как только появится.
struct Aside {
    near: PathBuf,
    folders: Vec<String>,
    /// Что не вышло, строкой для ленты.
    left: Option<String>,
}

impl Aside {
    /// Переставляет сборку в копию. Не вышло — сессия соберёт сама.
    fn put_in(self, at: &Path) -> Option<String> {
        for folder in &self.folders {
            let to = at.join(folder);
            if !to.exists() {
                let _ = to.parent().map(fs::create_dir_all);
                let _ = fs::rename(self.near.join(folder), to);
            }
        }
        let _ = fs::remove_dir_all(&self.near);
        self.left
    }
}

pub(crate) struct Tree {
    pub(crate) path: PathBuf,
    pub(crate) branch: Option<String>,
}

impl Work {
    /// Без веток: спросить git о самом проекте.
    pub fn at(project: &Path) -> Self {
        Self { project: project.to_owned(), into: String::new(), base: None, agreed: None, build: Vec::new() }
    }

    /// Где лежит рабочая копия задачи: сессия узнаёт эту папку из своего правила.
    pub fn dir(&self, issue: &str) -> PathBuf {
        self.project.join(".claude/worktrees").join(rules::task_branch(issue))
    }

    /// Чужое начало общей ветки: коммиты, от которых она создана и которых нет в основной. Всё это
    /// влилось бы в неё вместе с задачами: из самой общей ветки или из веток `tasks`, начатых от неё
    /// раньше, чем её переставили. Ветки, переставленные на основную, чужого не несут; без записи о
    /// начале (ветку завёл человек) судить не по чему.
    pub fn strays(&self, tasks: impl FnOnce() -> Result<Vec<String>>) -> Result<Option<Stray>> {
        let Some(base) = &self.base else { return Ok(None) };
        if !self.has(&self.into)? || !self.has(base)? {
            return Ok(None);
        }
        let known = self.raw(&self.project, &["config", "--get", &self.fork_key()])?;
        let fork = known.out.trim();
        if known.code != Some(0) || self.holds(fork, &self.commit(base)?)? {
            return Ok(None);
        }
        let trees = self.trees()?;
        let carrier = |branch: String| {
            // Папку копии могли удалить руками, а git ещё считает ветку открытой в ней.
            let tree = trees.iter().find(|t| t.branch.as_ref() == Some(&branch) && t.path.exists());
            let at = tree.map_or_else(|| self.dir(&branch), |t| t.path.clone());
            Carrier { branch, at, open: tree.is_some() }
        };
        let shared = self.holds(fork, &self.tip()?)?.then(|| carrier(self.into.clone()));
        let mut stale = Vec::new();
        for branch in tasks()?.iter().map(|id| rules::task_branch(id)) {
            if self.has(&branch)? && self.holds(fork, &self.commit(&branch)?)? {
                stale.push(carrier(branch));
            }
        }
        if shared.is_none() && stale.is_empty() {
            return Ok(None);
        }
        let range = format!("{}..{fork}", self.commit(base)?);
        let commits = self.git(&self.project, &["log", "--oneline", "--no-decorate", "-n", "5", &range])?;
        let short = self.git(&self.project, &["rev-parse", "--short=12", fork])?;
        Ok(Some(Stray { fork: short.trim().to_owned(), commits: commits.trim_end().to_owned(), shared, tasks: stale }))
    }

    /// Готовит ветку и рабочую копию задачи; начатые раньше отдаёт как есть. Возвращает строки
    /// для ленты.
    pub fn start(&self, issue: &str) -> Result<Vec<String>> {
        let (branch, at) = (rules::task_branch(issue), self.dir(issue));
        if !self.has(&self.into)? {
            let from = self.source()?;
            let commit = self.git(&self.project, &["rev-parse", "--verify", &format!("{from}^{{commit}}")])?;
            self.git(&self.project, &["branch", "--no-track", &self.into, commit.trim()])?;
            // Вместе с веткой git уберёт и эту запись.
            self.git(&self.project, &["config", &self.fork_key(), commit.trim()])?;
        }
        if let Some(tree) = self.trees()?.into_iter().find(|t| t.branch.as_ref() == Some(&branch)) {
            if tree.path == at && at.exists() {
                return Ok(Vec::new());
            }
            ensure!(!tree.path.exists(), "ветка {branch} открыта в другой папке: {}", tree.path.display());
            // Папку удалили руками, а запись о ней у git осталась.
            self.git(&self.project, &["worktree", "prune"])?;
        }
        let path = at.display().to_string();
        let ready = self.set_aside(&at);
        if self.has(&branch)? {
            self.git(&self.project, &["worktree", "add", "-q", &path, &branch])?;
        } else {
            self.git(&self.project, &["worktree", "add", "-q", "--no-track", "-b", &branch, &path, &self.into])?;
        }
        Ok(ready.put_in(&at).into_iter().chain(self.bring(&at)).collect())
    }

    /// Клонирует готовую сборку рядом с будущей копией — раньше, чем git разложит в ней код. Cargo и make судят о
    /// свежести по времени файлов: сборка, законченная в папке проекта позже, сошла бы за сборку этого кода.
    fn set_aside(&self, at: &Path) -> Aside {
        let near = at.with_file_name(format!(".build-{}", at.file_name().unwrap_or_default().to_string_lossy()));
        // Осталась от очереди, которую убили на этом месте.
        let _ = fs::remove_dir_all(&near);
        let (mut folders, mut left) = (Vec::new(), None);
        for folder in &self.build {
            let (from, to) = (self.project.join(folder), near.join(folder));
            if !from.is_dir() {
                continue;
            }
            let ignored = self.ask(&self.project, &["check-ignore", "-q", folder]).unwrap_or(false);
            let done = match to.parent().map(fs::create_dir_all) {
                // Иначе сборка встала бы в копии рядом с работой задачи как новые файлы.
                _ if !ignored => Err(anyhow::anyhow!("её нет в .gitignore")),
                Some(Err(e)) => Err(e.into()),
                _ => clone(&from, &to),
            };
            match done {
                Ok(()) => folders.push(folder.clone()),
                Err(e) => left = Some(words::build_left(folder, &format!("{e:#}"))),
            }
        }
        Aside { near, folders, left }
    }

    /// Приносит в новую копию то, чего нет в git: зависимости и файлы из `.worktreeinclude`.
    /// Не вышло — сессия поставит их сама. Возвращает строки для ленты.
    fn bring(&self, at: &Path) -> Vec<String> {
        let inner = fs::read_dir(&self.project).into_iter().flatten().flatten().map(|e| e.path());
        let parents = inner.filter(|p| p.is_dir() && !p.ends_with(".claude")).chain([self.project.clone()]);
        let deps = parents.flat_map(|p| DEPS.map(|d| p.join(d))).filter(|p| p.is_dir());
        let deps: Vec<PathBuf> = deps.filter_map(|p| p.strip_prefix(&self.project).ok().map(Path::to_owned)).collect();
        let (files, dropped) = self.included_files(&deps);
        let (mut left, mut why) = (Vec::new(), String::new());
        for (path, dep) in deps.iter().map(|p| (p, true)).chain(files.iter().map(|p| (p, false))) {
            let (from, to) = (self.project.join(path), at.join(path));
            let ignored = self.ask(&self.project, &["check-ignore", "-q", &path.display().to_string()]);
            if to.exists() || !ignored.is_ok_and(|yes| yes) {
                continue;
            }
            if !dep && path.components().count() > 1 {
                let _ = to.parent().map(fs::create_dir_all);
            }
            let Err(e) = clone(&from, &to) else { continue };
            let _ = fs::remove_dir_all(&to);
            if dep {
                left.push(path.display().to_string());
                why = format!("{e:#}");
            } else {
                // Названный человеком файл нужен и без клона, в отличие от гигабайтов зависимостей.
                let _ = fs::copy(&from, &to);
            }
        }
        left.sort();
        let mut lines = Vec::new();
        if !left.is_empty() {
            lines.push(words::deps_left(&left, &why));
        }
        if !dropped.is_empty() {
            lines.push(words::not_brought(&dropped));
        }
        lines.extend(deps.iter().filter_map(|d| behind(at, d)));
        lines
    }

    /// Файлы из `.worktreeinclude`, которые стоит принести, и то из названного, что не приносится.
    fn included_files(&self, deps: &[PathBuf]) -> (Vec<PathBuf>, BTreeSet<String>) {
        let (mut files, mut dropped) = (Vec::new(), BTreeSet::new());
        if !self.project.join(".worktreeinclude").exists() {
            return (files, dropped);
        }
        let args = ["ls-files", "-z", "--others", "--ignored", "--exclude-from=.worktreeinclude"];
        let listed = self.git(&self.project, &args).unwrap_or_default();
        for name in listed.split('\0').filter(|f| !f.is_empty()) {
            let path = Path::new(name);
            if under(name, ".claude/worktrees") {
                dropped.insert(".claude/worktrees".to_owned());
            } else if name.starts_with(".claude/") || deps.iter().any(|d| path.starts_with(d)) {
                continue;
            } else if let Some(skipped) = junk(name) {
                dropped.insert(skipped);
            } else {
                files.push(path.to_owned());
            }
        }
        (files, dropped)
    }

    /// Готова ли работа к проверке: закоммичена и содержит весь код общей ветки. Новый код
    /// вливается здесь же. Правит он рядом с задачей — сессия проверяет всё ещё раз; в других местах
    /// тех же файлов — их имена отданы вместе с вершинами, и хватит проверок очереди: возврат стоит
    /// дороже, чем находит.
    pub fn settle(&self, issue: &str) -> Result<(Tips, Vec<String>), Flaw> {
        let (branch, at) = (rules::task_branch(issue), self.copy(issue)?);
        if self.merging(&at)? {
            return Err(Flaw::Conflict { files: self.unmerged(&at)? });
        }
        let dirty = self.dirty(&at)?;
        if !dirty.is_empty() {
            return Err(Flaw::Uncommitted { files: dirty });
        }
        let tips = self.tips(issue)?;
        if self.ask(&self.project, &["merge-base", "--is-ancestor", &tips.into, &tips.task])? {
            return Ok((tips, Vec::new()));
        }
        let both = self.both(&tips)?;
        // До слияния: после него общим началом станет сама общая ветка.
        let close = self.close(&tips, &both)?;
        let text = format!("Merge branch '{}' into {branch}", self.into);
        let merge = self.raw(&at, &["merge", "-q", "-m", &text, &tips.into])?;
        if merge.code == Some(0) {
            if close {
                return Err(Flaw::NewCode { files: both.join(", ") });
            }
            // Общая ветка — та, что влита: за это время её могли сдвинуть, и `forward` это увидит.
            return Ok((Tips { task: self.tips(issue)?.task, into: tips.into }, both));
        }
        if self.merging(&at)? {
            return Err(Flaw::Conflict { files: self.unmerged(&at)? });
        }
        Err(Flaw::Failed { error: reason(&merge) })
    }

    /// Откуда рабочая копия возьмёт файлы: общая ветка, а пока её нет — то, от чего она начнётся.
    pub fn source(&self) -> Result<String> {
        let base = self.base.as_deref().unwrap_or("HEAD");
        Ok(if self.has(&self.into)? { self.into.clone() } else { base.to_owned() })
    }

    pub fn tips(&self, issue: &str) -> Result<Tips> {
        let task = rules::task_branch(issue);
        let [one, two] = [&task, &self.into].map(|branch| format!("refs/heads/{branch}^{{commit}}"));
        if let Ok(both) = self.git(&self.project, &["rev-parse", &one, &two])
            && let [task, into] = both.lines().collect::<Vec<_>>()[..]
        {
            return Ok(Tips { task: task.to_owned(), into: into.to_owned() });
        }
        // Какой-то из веток нет: ошибка должна назвать её.
        Ok(Tips { task: self.commit(&task)?, into: self.tip()? })
    }

    /// Что в ветке задачи уже сделано. Слияния общей ветки не в счёт: их делает очередь.
    pub fn left(&self, issue: &str) -> Result<Left> {
        // Очередь ещё не начата, а копия осталась от прежней: общая ветка начнётся от `source`.
        let own = format!("{}..{}", self.source()?, self.commit(&rules::task_branch(issue))?);
        let commits = self.git(&self.project, &["log", "--oneline", "--no-decorate", "--no-merges", &own])?;
        Ok(Left { commits: commits.trim_end().to_owned(), changes: self.dirty(&self.dir(issue))? })
    }

    /// Коммиты самой задачи, что уходят в общую ветку, новые первыми.
    pub fn commits(&self, tips: &Tips) -> Result<String> {
        let own = format!("{}..{}", tips.into, tips.task);
        Ok(self.git(&self.project, &["log", "--oneline", "--no-decorate", "--no-merges", &own])?.trim_end().to_owned())
    }

    /// Изменил ли агент работу после коммита `seen`: новый коммит или незакоммиченное в копии.
    pub fn moved(&self, issue: &str, seen: &str) -> Result<bool> {
        Ok(self.tips(issue)?.task != seen || !self.dirty(&self.dir(issue))?.is_empty())
    }

    /// Нет ли в работе после коммита `seen` ничего, кроме общей ветки, которую вливала сама очередь:
    /// каждое слияние там — ровно то, что вышло бы у git без чужих правок.
    pub fn only_caught_up(&self, seen: &str, tips: &Tips) -> Result<bool> {
        let mut at = tips.task.clone();
        while at != seen {
            let line = self.git(&self.project, &["rev-list", "--parents", "-n1", &at])?;
            let [_, own, other] = line.split_whitespace().collect::<Vec<_>>()[..] else { return Ok(false) };
            if !self.within(other, &tips.into)? || self.melt(own, other)?.ok() != Some(self.tree(&at)?) {
                return Ok(false);
            }
            at = own.to_owned();
        }
        Ok(true)
    }

    /// Рабочая копия задачи, если она есть и открыта на её ветке.
    fn copy(&self, issue: &str) -> Result<PathBuf, Flaw> {
        let (branch, at) = (rules::task_branch(issue), self.dir(issue));
        let open = self.trees()?.iter().any(|t| t.path.exists() && t.branch.as_ref() == Some(&branch) && t.path == at);
        if open {
            Ok(at)
        } else {
            Err(Flaw::Failed { error: format!("нет рабочей копии {}", at.display()) })
        }
    }

    /// Коммитит всё, что человек оставил в копии задачи, с её названием; начатое слияние доводит, если он
    /// разобрал конфликты.
    pub fn commit_all(&self, issue: &str, title: &str) -> Result<(), Flaw> {
        let at = self.copy(issue)?;
        let merging = self.merging(&at)?;
        if merging {
            let files = self.unresolved(&at)?;
            if !files.is_empty() {
                return Err(Flaw::Conflict { files: files.join("\n") });
            }
        }
        if merging || !self.dirty(&at)?.is_empty() {
            self.git(&at, &["add", "-A"])?;
            self.git(&at, &["commit", "-q", "-m", &format!("{issue}: {title}")])?;
        }
        Ok(())
    }

    /// Отпечаток того, что сохранено в копии задачи, и всё ли закоммичено; `None` — копии нет или в ней
    /// неразобранный конфликт.
    pub fn saved(&self, issue: &str) -> Result<Option<(u64, bool)>> {
        let at = self.dir(issue);
        if !at.exists() {
            return Ok(None);
        }
        let head = self.git(&at, &["rev-parse", "HEAD"])?;
        let args = ["status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"];
        let mut own = self.muted(&at, &args)?;
        // Смотрят каждые две секунды, а замок индекса помешал бы git самого человека.
        own.insert("GIT_OPTIONAL_LOCKS".into(), "0".into());
        let done = self.exec(&at, &[&INERT[..], &args].concat(), own)?;
        ensure!(done.code == Some(0), "git status: {}", reason(&done));
        // Обе стороны конфликта помечены `U`, `AA` или `DD`.
        let sides =
            |line: &str| line.starts_with("AA") || line.starts_with("DD") || line.chars().take(2).any(|c| c == 'U');
        if done.out.split('\0').any(sides) && !self.unresolved(&at)?.is_empty() {
            return Ok(None);
        }
        let mut hash = DefaultHasher::new();
        head.hash(&mut hash);
        for line in done.out.split('\0').filter(|line| line.len() > 3) {
            line.hash(&mut hash);
            let file = at.join(&line[3..]);
            let Ok(about) = fs::symlink_metadata(&file) else { continue };
            // По содержимому: проверка могла переписать файл тем же, и время изменения гоняло бы её по кругу.
            if about.is_file() && about.len() <= READ_WHOLE {
                fs::read(&file).unwrap_or_default().hash(&mut hash);
            } else {
                (about.len(), about.modified().ok()).hash(&mut hash);
            }
        }
        Ok(Some((hash.finish(), done.out.is_empty())))
    }

    /// Незакоммиченное в папке; пусто — чисто.
    pub fn dirty(&self, at: &Path) -> Result<String> {
        Ok(self.git(at, &["status", "--porcelain"])?.trim_end().to_owned())
    }

    /// Отпечаток дерева в этой папке; `None` — в ней есть незакоммиченное, и коммит её не описывает.
    pub fn clean_tree(&self, at: &Path) -> Result<Option<String>> {
        // Настройка человека `status.showUntrackedFiles` не должна прятать новые файлы.
        if !self.git(at, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty() {
            return Ok(None);
        }
        Ok(Some(self.git(at, &["rev-parse", "HEAD^{tree}"])?.trim().to_owned()))
    }

    /// Отпечаток дерева коммита.
    pub fn tree(&self, commit: &str) -> Result<String> {
        Ok(self.git(&self.project, &["rev-parse", &format!("{commit}^{{tree}}")])?.trim().to_owned())
    }

    /// Что лежит по пути в этом коммите: права и отпечаток содержимого; пусто — файла нет.
    pub fn entry(&self, tip: &str, path: &str) -> Result<String> {
        self.git(&self.project, &["--literal-pathspecs", "ls-tree", "--full-tree", tip, "--", path])
    }

    /// Какие тесты задача удалила или пропустила и какие настройки проверок изменила; пусто — ничего.
    pub fn cut_tests(&self, tips: &Tips) -> Result<(Vec<Cut>, BTreeSet<String>)> {
        let range = format!("{}..{}", tips.into, tips.task);
        let mut cut = Vec::new();
        let watch = self.watch(tips)?;
        for (kind, old, new) in &self.changed(&range)? {
            // Строка без подробностей: согласие сверяется по ней целиком.
            // Обе стороны переименования: git сам решает, что на что похоже, и может выдать новый файл
            // настроек за переезд того, на чей уход человек уже согласился.
            for path in [Some(old), (new != old).then_some(new)].into_iter().flatten() {
                let mut line = watch.line(path);
                let mut free = watch.only_skill(path);
                // Скилл очереди тоже может объявить хук: такая правка — хук, а не скилл.
                if (line.is_none() || free)
                    && watch.names(path).0.iter().any(|n| among_skills(n))
                    && self.hooked(tips, path)?
                {
                    (line, free) = (Some(words::hook_changed(path)), false);
                }
                // Такой скилл выполняет команду или берёт права без вопроса раньше, чем его увидит ревью.
                free = free && !self.acts(&watch, tips, path)?;
                if let Some(line) = line {
                    cut.push(Cut { line, settings: Some(path.clone()), free });
                }
            }
            if kind == "D" && is_test(old) {
                cut.push(Cut::test(format!("{old}: файл удалён")));
            } else if kind.starts_with('R') && is_test(old) && !still_test(old, new) {
                cut.push(Cut::test(format!("{old}: больше не тест, теперь это {new}")));
            }
            if kind == "D" || !is_test(new) {
                continue;
            }
            // По одному файлу: имя из вывода git можно подделать строкой самого файла, а
            // .gitattributes — спрятать изменения.
            let args =
                ["--literal-pathspecs", "diff", "-M", "-U0", "--text", "--no-color", "--no-ext-diff", "--no-textconv"];
            let paths = [range.as_str(), "--", old, new];
            let diff = self.git(&self.project, &[&args[..], &paths[..]].concat())?;
            // Вместе с тестом, в котором стоит пропуск: согласие — на него, а не на любой такой же.
            let mut test = "";
            // Объявлений тестов убрано и добавлено: удалённый посреди файла тест виден только так.
            let (mut gone, mut came) = (0, 0);
            for line in diff.lines().skip_while(|l| !l.starts_with("@@")) {
                if let Some(hunk) = line.strip_prefix("@@") {
                    test = hunk.split_once("@@").map_or("", |(_, test)| test.trim());
                } else if let Some(removed) = line.strip_prefix('-') {
                    gone += usize::from(declares(removed));
                } else if let Some(added) = line.strip_prefix('+') {
                    came += usize::from(declares(added));
                    if skips(added, new) {
                        let place = if test.is_empty() { String::new() } else { format!(" (в {test})") };
                        cut.push(Cut::test(format!("{new}: {}{place}", added.trim())));
                    }
                }
            }
            if gone > came {
                cut.push(Cut::test(format!("{new}: тестов стало меньше на {}", gone - came)));
            }
        }
        Ok((cut, watch.unread))
    }

    /// Что под сторожем по общей ветке: копия задачи убрала бы из списка свой же файл. Ссылки — из
    /// обеих веток: лишняя только добавляет файлу имя, а без новых согласие не держало бы их цель.
    fn watch(&self, tips: &Tips) -> Result<Watch> {
        let tip = tips.into.as_str();
        let prefix = self.git(&self.project, &["rev-parse", "--show-prefix"])?;
        let prefix = prefix.trim_end_matches('\n');
        let (guard, list) = self.project_file(tip, GUARD)?.unwrap_or_else(|| (GUARD.to_owned(), String::new()));
        let own = list
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .map(crate::lists::guarded)
            .filter(|line| !line.is_empty())
            .map(|line| fold(&format!("{prefix}{line}")))
            .collect();
        let files = self.files(tip)?;
        let root = self.root()?;
        let mut links = self.links(&root, &files)?;
        links.extend(self.links(&root, &self.files(&tips.task)?)?);
        let builds = self.builds(tip)?;
        let mut watch =
            Watch { builds, own, links, scripts: Vec::new(), included: Vec::new(), unread: BTreeSet::new() };
        // Под всеми именами: настройки и файл сборки читаются и через ссылку.
        let named: Vec<(Vec<String>, &str)> =
            files.iter().filter(|f| f.is_plain()).map(|f| (watch.names(&f.path).0, f.id.as_str())).collect();
        (watch.scripts, watch.unread) = self.scripts(&root, prefix, &named)?;
        // Хуки скилла из подмодуля прочесть нечем, лежит он там сам или за ссылкой.
        for module in files.iter().filter(|f| f.mode == "160000") {
            let inside = watch.links.iter().filter(|l| l.to.as_ref().is_some_and(|to| under(to, &fold(&module.path))));
            let names = watch.names(&module.path).0.into_iter().chain(inside.map(|l| l.path.clone()));
            let holds = |n: &String| among_skills(n) || n.rsplit('/').next() == Some(".claude");
            let unread: Vec<String> = names.filter(holds).map(|n| words::commands_unread(&n)).collect();
            watch.unread.extend(unread);
        }
        for link in watch.links.iter().filter(|link| link.to.is_none()) {
            if watch.scripts.iter().any(|script| under(script, &link.path)) {
                watch.unread.insert(words::script_outside(&link.path));
            }
        }
        if watch.builds {
            watch.included = self.included(&named)?;
        }
        // Строки советуют, куда вписать путь: в старой папке — в тот список, что действует.
        watch.unread = watch.unread.iter().map(|line| line.replace(GUARD, &guard)).collect();
        Ok(watch)
    }

    /// Всё, что лежит в коммите. У подмодуля (режим 160000) читать нечего: это номер коммита.
    fn files(&self, tip: &str) -> Result<Vec<File>> {
        let list = self.git(&self.project, &["ls-tree", "-r", "-z", "--full-tree", tip])?;
        let file = |entry: &str| {
            let (head, path) = entry.split_once('\t')?;
            let mut head = head.split(' ');
            let (mode, id) = (head.next()?, head.nth(1)?);
            Some(File { mode: mode.to_owned(), id: id.to_owned(), path: path.to_owned() })
        };
        Ok(list.split('\0').filter_map(file).collect())
    }

    fn blob(&self, id: &str) -> Result<String> {
        self.git(&self.project, &["cat-file", "blob", id])
    }

    /// Ссылки коммита и то, куда они ведут.
    fn links(&self, root: &Path, files: &[File]) -> Result<Vec<Link>> {
        let mut targets = BTreeMap::new();
        for file in files.iter().filter(|f| f.mode == "120000") {
            targets.insert(fold(&file.path), self.blob(&file.id)?);
        }
        Ok(targets.keys().map(|path| follow(root, path, &targets)).collect())
    }

    /// Пути, которые называют команды, запускающиеся сами: из файлов настроек проекта (хуки и
    /// `SETTINGS_COMMANDS`) и хуки из frontmatter. Есть ли там файл, не проверяется:
    /// появится — команда его выполнит. Вторым отдаётся то, чего прочесть не вышло, строками для человека.
    fn scripts(
        &self,
        root: &Path,
        prefix: &str,
        named: &[(Vec<String>, &str)],
    ) -> Result<(Vec<String>, BTreeSet<String>)> {
        let settings = ["settings.json", "settings.local.json"].map(|f| fold(&format!("{prefix}.claude/{f}")));
        let root = format!("{}/", root.display());
        let mut all = BTreeSet::new();
        let mut unread = BTreeSet::new();
        // Файл, его команды и папки, от которых в них может считаться путь.
        let mut found = Vec::new();
        // Личный файл обычно не в git, а скрипты, которые он запускает, — в нём.
        let personal = self.project.join(".claude/settings.local.json");
        if personal.exists() {
            let text = if personal.is_file() { fs::read_to_string(&personal).ok() } else { None };
            match text.and_then(|text| settings_commands(&text)) {
                Some(commands) => found.push((&settings[1], commands, vec![prefix.to_owned()])),
                None => drop(unread.insert(words::commands_unread(&settings[1]))),
            }
        }
        for (names, id) in named {
            for name in names {
                let (commands, bases) = if settings.contains(name) {
                    let Some(commands) = settings_commands(&self.blob(id)?) else {
                        unread.insert(words::commands_unread(name));
                        continue;
                    };
                    (commands, vec![prefix.to_owned()])
                } else if among_skills(name) {
                    let body = self.blob(id)?;
                    if !declares_hooks(&body) {
                        continue;
                    }
                    let (mut commands, whole) = frontmatter_commands(&body);
                    let skill = folder(name);
                    let holder = name.split_once(".claude/").map_or("", |(holder, _)| holder);
                    let bases = vec![prefix.to_owned(), holder.to_owned(), format!("{skill}/")];
                    if let Some(head) = whole {
                        unread.insert(words::commands_unread(name));
                        // Что разобрать можно и так — под сторожем; о непонятных словах уже сказано.
                        for word in command_words(&head.replace(['{', '}', '[', ']', ','], " ")) {
                            all.extend(bases.iter().filter_map(|base| script_path(&root, base, &word)));
                        }
                    }
                    for command in &mut commands {
                        *command = command.replace("${CLAUDE_SKILL_DIR}", ".");
                    }
                    (commands, bases)
                } else {
                    continue;
                };
                found.push((name, commands, bases));
            }
        }
        for (name, commands, bases) in found {
            for command in &commands {
                unread.extend(unresolved(command).iter().map(|word| words::script_unread(name, word)));
                for word in command_words(command) {
                    all.extend(bases.iter().filter_map(|base| script_path(&root, base, &word)));
                }
            }
        }
        Ok((all.into_iter().collect(), unread))
    }

    /// Шаблоны путей, которые `Makefile` и `justfile` подключают, и они сами подключают дальше.
    fn included(&self, named: &[(Vec<String>, &str)]) -> Result<Vec<String>> {
        // Файл, его blob и папка, от которой считаются пути внутри.
        let mut ahead = Vec::new();
        for (names, id) in named {
            for name in names {
                if let Some(just) = build_file(name) {
                    ahead.push((*id, folder(name).to_owned(), just));
                }
            }
        }
        let mut seen = BTreeSet::new();
        let mut all = BTreeSet::new();
        while let Some((id, base, just)) = ahead.pop() {
            if !seen.insert((id, base.clone(), just)) {
                continue;
            }
            let body = self.blob(id)?;
            let found = if just { just_imports(&body) } else { make_includes(&body) };
            for pattern in found.iter().filter_map(|word| pattern(&base, word)) {
                for (names, id) in named {
                    if let Some(name) = names.iter().find(|n| matches(&pattern, n)) {
                        // `just` считает путь от файла, который подключает, `make` — от своей папки.
                        let next = if just { folder(name).to_owned() } else { base.clone() };
                        ahead.push((*id, next, just));
                    }
                }
                all.insert(pattern);
            }
        }
        Ok(all.into_iter().collect())
    }

    /// Объявляет ли файл из папок Claude Code хуки — в общей ветке или в задаче. Ссылка или подмодуль
    /// на его месте тоже считаются: что за ними окажется, по изменениям не видно.
    fn hooked(&self, tips: &Tips, path: &str) -> Result<bool> {
        for tip in [&tips.into, &tips.task] {
            let entry = self.entry(tip, path)?;
            let mut head = entry.split_whitespace();
            match (head.next(), head.next(), head.next()) {
                (Some("120000" | "160000"), _, _) => return Ok(true),
                (_, Some("blob"), Some(id)) if declares_hooks(&self.blob(id)?) => return Ok(true),
                _ => {}
            }
        }
        Ok(false)
    }

    /// Выполняет ли что-то сам скилл, файл которого изменён: смотрятся этот файл и `SKILL.md` каждого
    /// скилла, под чьим именем он открывается, где бы тот ни лежал за ссылками. `SKILL.md` не нашёлся
    /// в общей ветке — тоже «да»: принесённый самой задачей за прежний не считается.
    fn acts(&self, watch: &Watch, tips: &Tips, path: &str) -> Result<bool> {
        let wanted: BTreeSet<String> = watch.names(path).0.iter().filter_map(|name| skill_md(name)).collect();
        for tip in [&tips.into, &tips.task] {
            let mut found = BTreeSet::new();
            for file in self.files(tip)?.iter().filter(|f| f.is_plain()) {
                let owns: Vec<String> = watch.names(&file.path).0.into_iter().filter(|n| wanted.contains(n)).collect();
                if (file.path == path || !owns.is_empty()) && runs_by_itself(&self.blob(&file.id)?) {
                    return Ok(true);
                }
                found.extend(owns);
            }
            if *tip == tips.into && found != wanted {
                return Ok(true);
            }
        }
        Ok(wanted.is_empty())
    }

    /// Идёт ли проверка проекта через `make` или `just`. Читается общая ветка: выполняется она.
    fn builds(&self, tip: &str) -> Result<bool> {
        for script in [finish::CHECK, ending::SCRIPT] {
            if self.project_file(tip, script)?.is_some_and(|(_, body)| calls_build(&body)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Изменённые пути входа, доступа и миграций. Переименование считается по обоим именам: увести
    /// проверку доступа в файл с обычным именем — тоже изменить её.
    pub fn risky(&self, tips: &Tips) -> Result<Vec<String>> {
        let changed = self.changed(&format!("{}..{}", tips.into, tips.task))?;
        let all: BTreeSet<_> = changed.into_iter().flat_map(|(_, old, new)| [old, new]).collect();
        Ok(all.into_iter().filter(|path| is_risky(path)).collect())
    }

    /// Что задача изменила — для правил по видам. Переименование считается по обоим именам.
    pub fn shape(&self, tips: &Tips) -> Result<Touched> {
        let changed = self.changed(&format!("{}..{}", tips.into, tips.task))?;
        let paths: BTreeSet<_> = changed.into_iter().flat_map(|(_, old, new)| [old, new]).collect();
        Ok(Touched { paths: paths.into_iter().collect(), checks: !self.cut_tests(tips)?.0.is_empty() })
    }

    /// Что задача изменила к этой минуте, вместе с незакоммиченным. Считается от общего начала: пока она
    /// работала, общая ветка могла уйти вперёд, а чужие правки ей не в счёт.
    pub fn so_far(&self, issue: &str) -> Result<Touched> {
        let tips = self.tips(issue)?;
        let base = self.git(&self.project, &["merge-base", &tips.into, &tips.task])?.trim().to_owned();
        let at = self.dir(issue);
        if !at.exists() {
            return self.shape(&Tips { into: base, ..tips });
        }
        let task = self.snapshot(&at)?;
        let mut touched = self.shape(&Tips { into: base, task })?;
        touched.paths.extend(self.new_files(&at)?);
        Ok(touched)
    }

    /// Коммит с тем, что лежит в папке. Ни ветку, ни файлы, ни список `git stash` не меняет.
    pub fn snapshot(&self, at: &Path) -> Result<String> {
        let made = self.git(at, &["stash", "create"])?.trim().to_owned();
        if !made.is_empty() {
            return Ok(made);
        }
        Ok(self.git(at, &["rev-parse", "HEAD"])?.trim().to_owned())
    }

    /// Новые файлы, которых git ещё не знает, от корня репозитория.
    pub fn new_files(&self, at: &Path) -> Result<Vec<String>> {
        let list = self.git(at, &["ls-files", "-z", "--others", "--exclude-standard", "--full-name"])?;
        Ok(list.split('\0').filter(|p| !p.is_empty()).map(str::to_owned).collect())
    }

    /// Файлы, которые с общего начала изменили и задача, и общая ветка. Тексты не в счёт: тестов
    /// они не ломают, а README правит почти каждая задача.
    fn both(&self, tips: &Tips) -> Result<Vec<String>> {
        let base = self.git(&self.project, &["merge-base", &tips.into, &tips.task])?;
        let names = |tip: &str| -> Result<BTreeSet<String>> {
            let all = self.changed(&format!("{}..{tip}", base.trim()))?;
            Ok(all.into_iter().flat_map(|(_, old, new)| [old, new]).filter(|f| !f.ends_with(".md")).collect())
        };
        Ok(names(&tips.task)?.intersection(&names(&tips.into)?).cloned().collect())
    }

    /// Правят ли обе стороны хоть в одном из этих файлов одно и то же место: между правками не
    /// больше `NEAR` строк общего предка или над ними одно объявление функции.
    fn close(&self, tips: &Tips, files: &[String]) -> Result<bool> {
        if files.is_empty() {
            return Ok(false);
        }
        let base = self.git(&self.project, &["merge-base", &tips.into, &tips.task])?;
        let base = base.trim();
        for path in files {
            let (ours, theirs) = (self.hunks(base, &tips.task, path)?, self.hunks(base, &tips.into, path)?);
            // Без кусков не сравнить: двоичный файл, одна смена прав.
            if ours.is_empty() || theirs.is_empty() {
                return Ok(true);
            }
            let body = self.text(base, path)?.unwrap_or_default();
            let declared: Vec<usize> =
                body.lines().enumerate().filter(|(_, line)| function(line)).map(|(i, _)| i).collect();
            // Функции над куском и объявленные в нём самом; вставка стоит после строки `start`.
            let owners = |(start, end): (usize, usize)| {
                let at = if start == end { start.saturating_sub(1) } else { start };
                let above = declared.iter().rev().find(|&&i| i <= at);
                let inside = declared.iter().filter(move |&&i| start <= i && i < end);
                above.into_iter().chain(inside).copied().collect::<BTreeSet<_>>()
            };
            for &one in &ours {
                let mine = owners(one);
                let near = |two: &(usize, usize)| one.0.max(two.0).saturating_sub(one.1.min(two.1)) <= NEAR;
                if theirs.iter().any(|two| near(two) || !mine.is_disjoint(&owners(*two))) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Что в `path` изменено от `base` до `tip`: строки `base` с нуля, конец не входит.
    fn hunks(&self, base: &str, tip: &str, path: &str) -> Result<Vec<(usize, usize)>> {
        // Без контекста: три строки вокруг склеили бы правки первой и седьмой.
        let args = ["--literal-pathspecs", "diff", "--no-renames", "--no-color", "--no-ext-diff", "--no-textconv"];
        let rest = ["-U0", "--inter-hunk-context=0", base, tip, "--", path];
        let diff = self.git(&self.project, &[&args[..], &rest].concat())?;
        let range = |line: &str| {
            let old = line.strip_prefix("@@ -")?.split(' ').next()?;
            let (at, count) = old.split_once(',').unwrap_or((old, "1"));
            let (at, count): (usize, usize) = (at.parse().ok()?, count.parse().ok()?);
            // У вставки `at` — строка, после которой она стоит.
            let start = if count == 0 { at } else { at - 1 };
            Some((start, start + count))
        };
        Ok(diff.lines().filter_map(range).collect())
    }

    /// Изменённые файлы: вид изменения, прежнее имя и новое.
    fn changed(&self, range: &str) -> Result<Vec<(String, String, String)>> {
        let list = self.git(&self.project, &["diff", "-z", "-M", "--name-status", range])?;
        let mut all = Vec::new();
        let mut parts = list.split('\0').filter(|p| !p.is_empty());
        while let (Some(kind), Some(old)) = (parts.next(), parts.next()) {
            let new = if kind.starts_with(['R', 'C']) { parts.next().unwrap_or(old) } else { old };
            all.push((kind.to_owned(), old.to_owned(), new.to_owned()));
        }
        Ok(all)
    }

    /// Меняет ли задача файл `path`, в каком бы регистре ни было имя: macOS откроет и такое.
    /// Папка перед ним не сверяется: diff называет пути от корня репозитория, а одно имя папки
    /// macOS принимает в разных формах Unicode. Лишний раз позвать человека не страшно.
    pub fn touches(&self, tips: &Tips, path: &str) -> Result<bool> {
        let (wanted, nested) = (fold(path), fold(&format!("/{path}")));
        let hit = |name: &str| {
            let name = fold(name);
            name == wanted || name.ends_with(&nested)
        };
        let changed = self.changed(&format!("{}..{}", tips.into, tips.task))?;
        Ok(changed.iter().any(|(_, old, new)| hit(old) || hit(new)))
    }

    /// Файлы задачи по убыванию изменённых строк.
    pub fn by_size(&self, tips: &Tips) -> Result<Vec<String>> {
        let list =
            self.git(&self.project, &["diff", "-z", "-M", "--numstat", &format!("{}..{}", tips.into, tips.task)])?;
        largest(&list)
    }

    /// Изменения задачи текстом, а с `since` — только новые после этого коммита. Файл, который не
    /// поместился, назван: его прочтут сами. `ranges` — диапазоны задач с принятым без человека:
    /// чего из них по общей разнице не видно, дописано отдельно.
    pub fn diff(&self, tips: &Tips, since: Option<&str>, ranges: &[Range]) -> Result<String> {
        let from = self.seen(tips, since);
        let range = format!("{from}..{}", tips.task);
        let mut all = String::new();
        // Файлы — только самой задачи: после прошлого раза в неё могли влить чужой код.
        for (_, old, new) in self.changed(&format!("{}..{}", tips.into, tips.task))? {
            self.append(&mut all, "", &range, &old, &new)?;
        }
        for Lost { from, to, old, new } in self.lost(tips, &from, ranges)? {
            let head = format!("Accepted change {}..{to}, not visible in the diff above:\n", short(&from));
            self.append(&mut all, &head, &format!("{from}..{to}"), &old, &new)?;
        }
        Ok(all)
    }

    fn append(&self, all: &mut String, head: &str, range: &str, old: &str, new: &str) -> Result<()> {
        let args = ["--literal-pathspecs", "diff", "-M", "-D", "--no-color", "--no-ext-diff", "--no-textconv"];
        let one = self.git(&self.project, &[&args[..], &[range, "--", old, new]].concat())?;
        if one.is_empty() {
            return Ok(());
        }
        all.push_str(head);
        // Изменения прячет и .gitattributes: о таком файле нужно сказать.
        let hidden = !one.contains("\n@@") && one.contains("\nBinary files ");
        if hidden || one.len() > FILE_MAX || all.len() + one.len() > DIFF_MAX {
            all.push_str(&format!("{new}: changed, but its changes are not shown here; if it is text, read it\n"));
        } else {
            all.push_str(&one);
        }
        Ok(())
    }

    /// С чего смотреть: прошлый просмотренный коммит, а если его нет — общая ветка.
    fn seen(&self, tips: &Tips, since: Option<&str>) -> String {
        let known = |c: &&str| self.ask(&self.project, &["cat-file", "-e", c]).is_ok_and(|yes| yes);
        since.filter(known).unwrap_or(&tips.into).to_owned()
    }

    /// Тесты и скиллы очереди, изменения которых по разнице с `from` не видны: файл добавила одна
    /// задача, а убрала другая.
    fn lost(&self, tips: &Tips, from: &str, ranges: &[Range]) -> Result<Vec<Lost>> {
        let shown: BTreeSet<String> =
            self.changed(&format!("{}..{}", tips.into, tips.task))?.into_iter().map(|(_, old, _)| old).collect();
        let mut all = Vec::new();
        for (start, end) in ranges {
            for (_, old, new) in self.changed(&format!("{start}..{end}"))? {
                if !(is_test(&old) || flow_skill(&fold(&old))) {
                    continue;
                }
                let before = self.entry(start, &old)?;
                // Вернули, как было, или то же видно по общей разнице.
                if before == self.entry(&tips.task, &old)?
                    || shown.contains(&old) && before == self.entry(from, &old)?
                {
                    continue;
                }
                all.push(Lost { from: start.clone(), to: end.clone(), old, new });
            }
        }
        Ok(all)
    }

    /// Кладёт в `into` прежние версии тестов и скиллов очереди, которые задачи изменили или убрали
    /// после `since`: в diff удалённого нет, а без него не видно, что пропало. Вторая версия того же
    /// файла из `ranges` ложится в папку с именем коммита.
    pub fn lay_before(&self, tips: &Tips, since: Option<&str>, ranges: &[Range], into: &Path) -> Result<()> {
        let from = self.seen(tips, since);
        // Ссылку на этом месте мог закоммитить агент: писать сквозь неё нельзя.
        match fs::symlink_metadata(into) {
            Ok(old) if old.is_dir() => fs::remove_dir_all(into)?,
            Ok(_) => fs::remove_file(into)?,
            Err(_) => {}
        }
        for (_, old, _) in self.changed(&format!("{}..{}", tips.into, tips.task))? {
            if !(is_test(&old) || flow_skill(&fold(&old))) {
                continue;
            }
            if let Some(body) = self.text(&from, &old)? {
                put(&into.join(&old), &body)?;
            }
        }
        for lost in self.lost(tips, &from, ranges)? {
            let Some(body) = self.text(&lost.from, &lost.old)? else { continue };
            let mut to = into.join(&lost.old);
            if fs::read_to_string(&to).is_ok_and(|there| there != body) {
                to = into.join(short(&lost.from)).join(&lost.old);
            }
            put(&to, &body)?;
        }
        Ok(())
    }

    /// Текст файла в коммите; `None` — файла там нет, а ссылка и подмодуль — не текст.
    fn text(&self, tip: &str, path: &str) -> Result<Option<String>> {
        let entry = self.entry(tip, path)?;
        let mut head = entry.split_whitespace();
        let (Some("100644" | "100755"), Some("blob"), Some(id)) = (head.next(), head.next(), head.next()) else {
            return Ok(None);
        };
        self.blob(id).map(Some)
    }

    /// Какие файлы задачи изменились после коммита `since`. В тексте `diff` их имён не искать:
    /// большой файл он только называет, а вид имени задают настройки git человека.
    pub fn touched(&self, tips: &Tips, since: Option<&str>) -> Result<Vec<String>> {
        let files: Vec<_> = self
            .changed(&format!("{}..{}", tips.into, tips.task))?
            .into_iter()
            .flat_map(|(_, old, new)| [old, new])
            .collect();
        if files.is_empty() {
            return Ok(files); // без имён git показал бы и чужое
        }
        let range = format!("{}..{}", self.seen(tips, since), tips.task);
        let mut args = vec!["--literal-pathspecs", "diff", "--no-renames", "--name-only", "-z", &range, "--"];
        args.extend(files.iter().map(String::as_str));
        Ok(self.git(&self.project, &args)?.split_terminator('\0').map(str::to_owned).collect())
    }

    /// Весь ли код ветки задачи в общей ветке. Ветки нет — ошибка: куда делся код, неизвестно.
    pub fn landed(&self, issue: &str) -> Result<bool> {
        let tips = self.tips(issue)?;
        self.ask(&self.project, &["merge-base", "--is-ancestor", &tips.task, &tips.into])
    }

    /// Влита ли работа, которую задача сама и сделала: в ветке есть свои коммиты, вершина уже в
    /// общей ветке, в копии ничего не брошено. Свои коммиты видны только по reflog: только что
    /// созданная ветка тоже «влита», а после слияния от общей её не отличить. Коммит, от которого
    /// ветку откатили, не в счёт: он никуда не влит.
    pub fn delivered(&self, issue: &str) -> Result<bool> {
        let branch = rules::task_branch(issue);
        if !self.has(&branch)? || !self.has(&self.into)? || !self.landed(issue)? {
            return Ok(false);
        }
        let at = self.dir(issue);
        if at.exists() && !self.dirty(&at)?.is_empty() {
            return Ok(false);
        }
        let name = format!("refs/heads/{branch}");
        let log = self.git(&self.project, &["reflog", "show", "--format=%H %gs", &name, "--"])?;
        for (commit, what) in log.lines().filter_map(|l| l.split_once(' ')) {
            let own = ["commit", "cherry-pick", "revert"].iter().any(|k| what.starts_with(k));
            if own && self.ask(&self.project, &["merge-base", "--is-ancestor", commit, &name])? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Меняет ли задача хоть один из этих файлов папки проекта, под любым из имён папки: новый файл
    /// заслонил бы старый, а лишний не нужен. Пути — в `.bdvr/`.
    pub fn rewrites(&self, tips: &Tips, files: &[&str]) -> Result<bool> {
        let paths: Vec<String> = files.iter().flat_map(|file| dotdir::names(file)).collect();
        Ok(self.blobs(&tips.task, &paths)? != self.blobs(&tips.into, &paths)?)
    }

    /// Отпечатки этих файлов в коммите; чего там нет, того нет и в ответе.
    fn blobs(&self, commit: &str, paths: &[String]) -> Result<BTreeMap<String, String>> {
        let mut args = vec!["ls-tree", "-z", commit, "--"];
        args.extend(paths.iter().map(String::as_str));
        let listed = self.git(&self.project, &args)?;
        let one = |entry: &str| {
            let (head, path) = entry.split_once('\t')?;
            Some((path.to_owned(), head.split(' ').nth(2)?.to_owned()))
        };
        Ok(listed.split('\0').filter_map(one).collect())
    }

    /// Двигает общую ветку на работу задачи. `false` — её сдвинул кто-то другой: проверить заново.
    /// `sure` — последняя сверка перед самой командой, которая двигает ветку.
    pub fn forward(&self, tips: &Tips, sure: Sure) -> Result<bool, Flaw> {
        self.advance(&self.into, tips, sure)
    }

    /// Двигает основную ветку на готовое из `joined`. `false` — её сдвинули: проверить заново.
    pub fn land(&self, base: &str, tips: &Tips, sure: Sure) -> Result<bool, Flaw> {
        self.advance(base, tips, sure)
    }

    /// Подтягивает ветку к коммиту `tip`, если своих коммитов в ней нет. `None` — уже там или свои есть.
    pub fn refresh(&self, branch: &str, tip: &str, sure: Sure) -> Result<Option<Range>, Flaw> {
        let now = self.commit(branch)?;
        if now == tip || !self.holds(&now, tip)? {
            return Ok(None);
        }
        let tips = Tips { task: tip.to_owned(), into: now };
        Ok(self.advance(branch, &tips, sure)?.then_some((tips.into, tips.task)))
    }

    fn advance(&self, branch: &str, tips: &Tips, sure: Sure) -> Result<bool, Flaw> {
        let open = self.trees()?.into_iter().find(|t| t.branch.as_deref() == Some(branch)).map(|t| t.path);
        let moved = |work: &Self| work.commit(branch).map(|now| now != tips.into);
        // Без кода ветки работа стёрла бы то, что влили другие.
        let whole = self.ask(&self.project, &["merge-base", "--is-ancestor", &tips.into, &tips.task])?;
        if !whole || moved(self)? {
            return Ok(false);
        }
        sure()?;
        let Some(open) = open else {
            let name = format!("refs/heads/{branch}");
            let done = self.raw(&self.project, &["update-ref", "-m", "bdvr", &name, &tips.task, &tips.into])?;
            return match done.code {
                Some(0) => Ok(true),
                _ if moved(self)? => Ok(false),
                _ => Err(Flaw::Failed { error: reason(&done) }),
            };
        };
        // Ветка открыта у человека: его файлы двигаются вместе с ней, а незакоммиченное git не тронет.
        let done = self.raw(&open, &["merge", "--ff-only", "-q", &tips.task])?;
        let said = format!("{}{}", done.out, done.err);
        match done.code {
            Some(0) => Ok(true),
            _ if said.contains("would be overwritten") || said.contains("untracked working tree files") => {
                Err(Flaw::UserFiles)
            }
            _ if moved(self)? => Ok(false),
            _ => Err(Flaw::Failed { error: reason(&done) }),
        }
    }

    /// Возвращает файлам под git в этой папке содержимое индекса.
    pub fn restore(&self, at: &Path) -> Result<()> {
        self.git(at, &["checkout", "--", "."]).map(drop)
    }

    /// Убирает копию и ветку задачи, код которой уже в общей ветке. Несохранённое git удалить не даст.
    pub fn tidy(&self, issue: &str, say: &dyn Fn(&str)) -> Result<()> {
        let branch = rules::task_branch(issue);
        ensure!(self.landed(issue)?, "код ветки {branch} не влит: оставляю её");
        let at = self.dir(issue);
        self.drop_branch(&branch, at.exists().then_some(&at), say)
    }

    /// Убирает копию и ветку, про которую уже проверено, что она влита.
    pub(crate) fn drop_branch(&self, branch: &str, at: Option<&PathBuf>, say: &dyn Fn(&str)) -> Result<()> {
        if let Some(at) = at {
            dolt::stop(at, &self.project, say);
            self.git(&self.project, &["worktree", "remove", &at.display().to_string()])?;
        }
        // -d сверял бы с веткой папки проекта.
        self.git(&self.project, &["branch", "-D", branch]).map(drop)
    }

    /// Локальные ветки репозитория.
    pub(crate) fn branches(&self) -> Result<Vec<String>> {
        let out = self.git(&self.project, &["for-each-ref", "--format=%(refname)", "refs/heads"])?;
        Ok(out.lines().filter_map(|l| l.strip_prefix("refs/heads/")).map(str::to_owned).collect())
    }

    /// Все ли коммиты ветки `branch` есть в ветке `into`.
    pub(crate) fn contains(&self, into: &str, branch: &str) -> Result<bool> {
        let (branch, into) = (format!("refs/heads/{branch}"), format!("refs/heads/{into}"));
        self.ask(&self.project, &["merge-base", "--is-ancestor", &branch, &into])
    }

    /// Всё, чего в копии нет в git, вместе с игнорируемым. Вложенный репозиторий — с `/` на конце.
    pub(crate) fn untracked(&self, at: &Path) -> Result<Vec<String>> {
        let out = self.git(at, &["ls-files", "-o", "-z"])?;
        Ok(out.split_terminator('\0').map(str::to_owned).collect())
    }

    /// Что в проекте под git.
    pub(crate) fn tracked(&self) -> Result<Vec<String>> {
        let out = self.git(&self.project, &["ls-files", "-z"])?;
        Ok(out.split_terminator('\0').map(str::to_owned).collect())
    }

    /// Что было под git и удалено или переименовано за всю историю открытой ветки.
    pub(crate) fn dropped(&self) -> Result<Vec<String>> {
        let args = ["log", "--no-renames", "--diff-filter=D", "--name-only", "--format=", "-z"];
        let out = self.git(&self.project, &args)?;
        Ok(out.split(['\0', '\n']).filter(|p| !p.is_empty()).map(str::to_owned).collect())
    }

    /// Чего нет в git и что не названо в `.gitignore`.
    pub(crate) fn unignored(&self) -> Result<Vec<String>> {
        let out = self.git(&self.project, &["ls-files", "-o", "-z", "--exclude-standard"])?;
        Ok(out.split_terminator('\0').map(str::to_owned).collect())
    }

    /// Где в файлах под git встречаются `names`: пары «файл, имя».
    pub(crate) fn mentions(&self, names: &[&str]) -> Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        // Порциями: у командной строки есть предел длины.
        for part in names.chunks(500) {
            let mut args = vec!["grep", "-z", "-o", "-I", "-F", "--no-textconv", "--no-color", "--full-name"];
            part.iter().for_each(|name| args.extend(["-e", name]));
            let done = self.raw(&self.project, &args)?;
            ensure!(matches!(done.code, Some(0 | 1)), "git grep: {}", reason(&done));
            let found = done.out.lines().filter_map(|l| l.split_once('\0'));
            out.extend(found.map(|(file, name)| (file.to_owned(), name.to_owned())));
        }
        Ok(out)
    }

    /// Вершина общей ветки.
    pub fn tip(&self) -> Result<String> {
        self.commit(&self.into)
    }

    /// Вершина общей ветки `tip` вместе со свежим кодом основной: `task` — что проверять, `into` — от
    /// чего считать изменения. Ошибка — файлы, которые не слились. Рабочая копия не нужна.
    pub fn joined(&self, tip: &str) -> Result<Result<Tips, String>> {
        let Some(base) = &self.base else {
            return Ok(Ok(Tips { task: tip.to_owned(), into: self.fork(tip)? }));
        };
        let into = self.commit(base)?;
        let tree = match self.news(tip, &into)? {
            Ok(Some(tree)) => tree,
            Ok(None) => return Ok(Ok(Tips { task: into.clone(), into })),
            Err(files) => return Ok(Err(files)),
        };
        if self.within(&into, tip)? {
            return Ok(Ok(Tips { task: tip.to_owned(), into }));
        }
        let text = format!("Merge branch '{base}' into {}", self.into);
        Ok(Ok(Tips { task: self.knot(&tree, &[tip, &into], &text)?, into }))
    }

    /// Дерево, где вместе и `tip`, и `into`. `None` — нового для `into` здесь нет: всё влито раньше, пусть и другими
    /// коммитами, как в pull request, который приняли одним общим. Ошибка — файлы, которые не слились.
    fn news(&self, tip: &str, into: &str) -> Result<Result<Option<String>, String>> {
        if self.within(tip, into)? {
            return Ok(Ok(None));
        }
        let tree = if self.within(into, tip)? {
            self.tree(tip)?
        } else {
            match self.melt(tip, into)? {
                Ok(tree) => tree,
                Err(files) => return Ok(Err(files)),
            }
        };
        let old = self.tree(into)?;
        Ok(Ok((tree != old).then_some(tree)))
    }

    /// Есть ли коммит `old` в истории `new`; оба здесь известны.
    fn within(&self, old: &str, new: &str) -> Result<bool> {
        self.ask(&self.project, &["merge-base", "--is-ancestor", old, new])
    }

    /// Дерево, где вместе и `tip`, и `other`, или файлы, которые не слились. Рабочая копия не нужна, ветки на месте.
    fn melt(&self, tip: &str, other: &str) -> Result<Result<String, String>> {
        let args = ["merge-tree", "--write-tree", "--name-only", "--no-messages", tip, other];
        let merge = self.raw(&self.project, &args)?;
        let mut lines = merge.out.lines();
        let tree = lines.next().unwrap_or_default();
        match merge.code {
            Some(0) => Ok(Ok(tree.to_owned())),
            Some(1) => Ok(Err(lines.collect::<Vec<_>>().join("\n"))),
            _ => bail!("git merge-tree: {}", reason(&merge)),
        }
    }

    /// Коммит слияния с этим деревом; ни одна ветка на него ещё не смотрит.
    fn knot(&self, tree: &str, parents: &[&str], text: &str) -> Result<String> {
        let mut args = vec!["commit-tree", tree, "-m", text];
        parents.iter().for_each(|parent| args.extend(["-p", parent]));
        Ok(self.git(&self.project, &args)?.trim().to_owned())
    }

    /// Добавляет в общую ветку коммит со стороны, например с сервера; `name` — откуда он. `None` — он в ней уже есть.
    /// Ошибка внутри — файлы, которые не слились.
    pub fn take(&self, other: &str, name: &str, sure: Sure) -> Result<Result<Option<Range>, String>, Flaw> {
        let tip = self.tip()?;
        if self.holds(other, &tip)? {
            return Ok(Ok(None));
        }
        let task = if self.holds(&tip, other)? {
            other.to_owned()
        } else {
            match self.melt(&tip, other)? {
                Ok(tree) => self.knot(&tree, &[&tip, other], &format!("Merge {name} into {}", self.into))?,
                Err(files) => return Ok(Err(files)),
            }
        };
        let tips = Tips { task, into: tip };
        // Ветку сдвинули в этот миг: возьмём в следующий раз.
        Ok(Ok(self.forward(&tips, sure)?.then_some((tips.into, tips.task))))
    }

    /// Коммит, которым кончается принятое сервером: код — как в нынешней основной ветке, а всё, что в `weighed`, за ним.
    /// Приняли его одним общим коммитом или вместе с правками — по самим коммитам это выглядело бы конфликтом.
    pub fn acceptance(&self, weighed: &[String]) -> Result<String> {
        let base = self.commit(self.base.as_deref().context("нет основной ветки")?)?;
        let parents: Vec<&str> = weighed.iter().chain([&base]).map(String::as_str).collect();
        self.knot(&self.tree(&base)?, &parents, &format!("{} is accepted", self.into))
    }

    /// Продолжает общую ветку от `end` из `acceptance`; сделанное в `tip` сверх принятого ложится поверх. `false` — ветку в
    /// этот миг сдвинули. Ошибка внутри — файлы, в которых это сверх не слилось.
    pub fn conclude(&self, tip: &str, end: &str, sure: Sure) -> Result<Result<bool, String>, Flaw> {
        let task = if self.within(tip, end)? {
            end.to_owned()
        } else {
            match self.melt(tip, end)? {
                Ok(tree) => self.knot(&tree, &[tip, end], &format!("Merge accepted {}", self.into))?,
                Err(files) => return Ok(Err(files)),
            }
        };
        self.forward(&Tips { task, into: tip.to_owned() }, sure).map(Ok)
    }

    /// Те из этих коммитов, что не входят в остальные: в последнем слиянии ветки есть и все прежние.
    pub fn latest(&self, commits: &[String]) -> Result<Vec<String>> {
        if commits.is_empty() {
            return Ok(Vec::new());
        }
        let mut args = vec!["merge-base", "--independent"];
        args.extend(commits.iter().map(String::as_str));
        Ok(self.git(&self.project, &args)?.lines().map(str::to_owned).collect())
    }

    /// Есть ли в основной ветке всё, что в этом коммите, пусть и другими коммитами.
    pub fn spent(&self, commit: &str) -> Result<bool> {
        self.spent_in(commit, &self.commit(self.base.as_deref().context("нет основной ветки")?)?)
    }

    /// То же о другом коммите вместо основной ветки: например, о ней же, но на сервере.
    pub fn spent_in(&self, commit: &str, into: &str) -> Result<bool> {
        Ok(self.news(commit, into)?.is_ok_and(|new| new.is_none()))
    }

    /// С какого коммита началась общая ветка: где она разошлась с тем, что открыто в папке проекта, или
    /// раньше, если так записано при её создании. Более поздней записи не верим: её мог сдвинуть агент,
    /// и ревью не увидело бы части работы.
    fn fork(&self, tip: &str) -> Result<String> {
        let parted = self.git(&self.project, &["merge-base", "HEAD", tip])?.trim().to_owned();
        let known = self.raw(&self.project, &["config", "--get", &self.fork_key()])?;
        let from = known.out.trim();
        let older = known.code == Some(0)
            && self.ask(&self.project, &["merge-base", "--is-ancestor", from, &parted]).unwrap_or(false);
        Ok(if older { from.to_owned() } else { parted })
    }

    fn fork_key(&self) -> String {
        format!("branch.{}.bdvrfork", self.into)
    }

    /// Убирает общую ветку, влитую в основную.
    pub fn drop_shared(&self) -> Result<()> {
        let Some(base) = &self.base else { return Ok(()) };
        if !self.has(&self.into)? {
            return Ok(());
        }
        ensure!(self.spent(&self.tip()?)?, "её код не влит в {base}");
        // Открытую в рабочей копии git не удалит и скажет где.
        self.git(&self.project, &["branch", "-D", &self.into]).map(drop)
    }

    /// Есть ли коммит `old` в истории `new`. Коммита больше нет в репозитории — значит, нет.
    pub fn holds(&self, old: &str, new: &str) -> Result<bool> {
        Ok(self.knows(old)? && self.within(old, new)?)
    }

    /// Есть ли этот коммит здесь: о чужом могут только сказать.
    pub fn knows(&self, commit: &str) -> Result<bool> {
        Ok(self.raw(&self.project, &["cat-file", "-e", commit])?.code == Some(0))
    }

    /// Коммит поверх `tip` без того, что появилось между `from` и `to`. Это слияние, где общее
    /// начало — `to`, а другая сторона — `from`. Ошибка — файлы, которые не слились.
    pub fn without(&self, tip: &str, from: &str, to: &str, message: &str) -> Result<Result<String, String>> {
        let base = format!("--merge-base={to}");
        let args = ["merge-tree", "--write-tree", "--name-only", "--no-messages", &base, tip, from];
        let merge = self.raw(&self.project, &args)?;
        let mut lines = merge.out.lines();
        let tree = lines.next().unwrap_or_default();
        match merge.code {
            Some(0) => {
                let commit = self.git(&self.project, &["commit-tree", tree, "-p", tip, "-m", message])?;
                Ok(Ok(commit.trim().to_owned()))
            }
            Some(1) => Ok(Err(lines.collect::<Vec<_>>().join("\n"))),
            _ => bail!("git merge-tree: {}", reason(&merge)),
        }
    }

    /// Один коммит поверх `tip` с деревом коммита `now`.
    pub fn squash(&self, tip: &str, now: &str, message: &str) -> Result<String> {
        let tree = self.tree(now)?;
        Ok(self.git(&self.project, &["commit-tree", &tree, "-p", tip, "-m", message])?.trim().to_owned())
    }

    pub fn commit(&self, branch: &str) -> Result<String> {
        let out = self.git(&self.project, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")])?;
        Ok(out.trim().to_owned())
    }

    /// Файл, каким он был в коммите; `None` — его там нет.
    pub fn find(&self, commit: &str, file: &str) -> Result<Option<String>> {
        let listed = self.git(&self.project, &["ls-tree", commit, "--", file])?;
        let blob = listed.split_whitespace().nth(2);
        blob.map(|id| self.git(&self.project, &["cat-file", "blob", id])).transpose()
    }

    /// Действующий файл из папки проекта, каким он был в коммите: путь и текст. `file` — путь в `.bdvr/`.
    pub fn project_file(&self, commit: &str, file: &str) -> Result<Option<(String, String)>> {
        let paths = dotdir::names(file);
        let mut blobs = self.blobs(commit, &paths)?;
        let first = paths.into_iter().find_map(|path| blobs.remove(&path).map(|id| (path, id)));
        first.map(|(path, id)| Ok((path, self.blob(&id)?))).transpose()
    }

    /// Раскладывает коммит в отдельную папку без ветки. Папку, которая осталась от прерванного
    /// прогона, заменяет: своего в ней ничего нет.
    pub fn lay(&self, name: &str, commit: &str, say: &dyn Fn(&str)) -> Result<PathBuf> {
        let at = self.project.join(".claude/worktrees").join(format!("{}-final", rules::task_branch(name)));
        if self.trees()?.iter().any(|t| t.path == at && t.branch.is_none()) {
            self.lift(&at, say)?;
        }
        ensure!(!at.exists(), "папка {} занята", at.display());
        let ready = self.set_aside(&at);
        self.git(&self.project, &["worktree", "add", "-q", "--detach", &at.display().to_string(), commit])?;
        ready.put_in(&at).into_iter().chain(self.bring(&at)).for_each(|line| say(&line));
        Ok(at)
    }

    /// Убирает папку прогона вместе с тем, что он в ней создал.
    pub fn lift(&self, at: &Path, say: &dyn Fn(&str)) -> Result<()> {
        dolt::stop(at, &self.project, say);
        self.git(&self.project, &["worktree", "remove", "--force", &at.display().to_string()]).map(drop)
    }

    fn unmerged(&self, at: &Path) -> Result<String> {
        Ok(self.git(at, &["diff", "--name-only", "--diff-filter=U"])?.trim_end().to_owned())
    }

    /// Файлы конфликта, о которых не видно, что его разобрали. Отметки git оставляет только в тексте, который
    /// сливал сам и который есть с обеих сторон: об остальных человек говорит через `git add` или `git rm`.
    fn unresolved(&self, at: &Path) -> Result<Vec<String>> {
        let out = self.git(at, &["ls-files", "-u", "-z"])?;
        let mut files: BTreeMap<&str, String> = BTreeMap::new();
        for (about, file) in out.split('\0').filter_map(|entry| entry.split_once('\t')) {
            files.entry(file).or_default().extend(about.chars().last());
        }
        let mut left = Vec::new();
        for (file, stages) in files {
            let both = stages.contains('2') && stages.contains('3');
            let attr = self.git(at, &["check-attr", "-z", "merge", "--", file])?;
            let merged = matches!(attr.split('\0').nth(2), Some("unspecified" | "set" | "text"));
            if !both || !merged || conflicted(&at.join(file)) {
                left.push(file.to_owned());
            }
        }
        Ok(left)
    }

    fn merging(&self, at: &Path) -> Result<bool> {
        self.ask(at, &["rev-parse", "-q", "--verify", "MERGE_HEAD"])
    }

    /// Заводит ветку на этом коммите; открытой ни в одной папке она не становится.
    pub fn begin(&self, branch: &str, commit: &str) -> Result<()> {
        self.git(&self.project, &["branch", "--no-track", branch, commit]).map(drop)
    }

    /// Что открыто в папке проекта: ветка или, без неё, сам коммит. `None` — коммитов здесь ещё нет.
    pub fn place(&self) -> Result<Option<String>> {
        let Some(branch) = self.open()? else {
            let done = self.raw(&self.project, &["rev-parse", "-q", "--verify", "HEAD"])?;
            return Ok((done.code == Some(0)).then(|| done.out.trim().to_owned()));
        };
        Ok(Some(branch))
    }

    /// Какая ветка открыта в папке проекта; `None` — открыт просто коммит.
    pub fn open(&self) -> Result<Option<String>> {
        let done = self.raw(&self.project, &["symbolic-ref", "-q", "--short", "HEAD"])?;
        Ok((done.code == Some(0)).then(|| done.out.trim().to_owned()))
    }

    pub fn has(&self, branch: &str) -> Result<bool> {
        self.ask(&self.project, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")])
    }

    pub(crate) fn trees(&self) -> Result<Vec<Tree>> {
        let out = self.git(&self.project, &["worktree", "list", "--porcelain"])?;
        let trees = out.split("\n\n").filter_map(|block| {
            let field = |name: &str| block.lines().find_map(|l| l.strip_prefix(name));
            Some(Tree { path: field("worktree ")?.into(), branch: field("branch refs/heads/").map(str::to_owned) })
        });
        Ok(trees.collect())
    }

    /// `core.hooksPath`, каким его видит git человека: без того, чем очередь сама выключает хуки.
    fn hooks_path(&self) -> Result<Option<String>> {
        let args = ["config", "--includes", "--type=path", "--get", "core.hooksPath"];
        let done = self.exec(&self.project, &args, BTreeMap::new())?;
        match done.code {
            Some(0) => Ok(Some(done.out.trim_end_matches('\n').to_owned())),
            Some(1) => Ok(None),
            _ => bail!("git config: {}", reason(&done)),
        }
    }

    /// Корень копии, в которой лежит проект.
    fn root(&self) -> Result<PathBuf> {
        Ok(self.git(&self.project, &["rev-parse", "--show-toplevel"])?.trim_end_matches('\n').into())
    }

    /// Такой ли файл папки хуков, каким его сделало слияние самой очереди: эта работа прошла
    /// проверки и есть в diff. Вершине общей ветки верить нельзя: сессия может сдвинуть её сама.
    /// `name` — имя из `git_prints`, `ranges` — влитое очередью, от старого к новому.
    pub fn merged(&self, name: &str, ranges: &[Range]) -> Result<bool> {
        // «~/…» — личный файл, даже если в проекте есть папка с именем «~».
        if name.starts_with(".git/") || name.starts_with("~/") || name == "core.hooksPath" {
            return Ok(false);
        }
        let root = self.root()?;
        let path: PathBuf = root.join(name).components().collect();
        let Ok(inner) = path.strip_prefix(&root) else { return Ok(false) };
        let inner = inner.display().to_string();
        let mut last = None;
        for (from, to) in ranges.iter().rev() {
            let args = ["--literal-pathspecs", "diff", "--name-only", from, to, "--", &inner];
            if !self.git(&root, &args)?.is_empty() {
                last = Some(to);
                break;
            }
        }
        let Some(to) = last else { return Ok(false) };
        let entry_at = |commit: &str| self.git(&root, &["--literal-pathspecs", "ls-tree", commit, "--", &inner]);
        let (entry, tip) = (entry_at(to)?, self.tip()?);
        // Слияние, после которого путь в общей ветке меняли или которого в ней больше нет, о
        // нынешнем файле не говорит.
        if entry != entry_at(&tip)? || !self.ask(&root, &["merge-base", "--is-ancestor", to, &tip])? {
            return Ok(false);
        }
        let found = match path.symlink_metadata() {
            Ok(found) => found,
            Err(e) => return Ok(e.kind() == io::ErrorKind::NotFound && entry.is_empty()),
        };
        if !found.is_file() {
            return Ok(false);
        }
        let mode = if found.permissions().mode() & 0o100 != 0 { "100755" } else { "100644" };
        // Без фильтров: они — команды из настроек, а их ещё не приняли.
        let blob = self.git(&root, &["hash-object", "--no-filters", "--", &inner])?;
        Ok(entry.starts_with(&format!("{mode} blob {}\t", blob.trim())))
    }

    /// Вопрос, на который git отвечает кодом: 0 — да, 1 — нет.
    fn ask(&self, at: &Path, args: &[&str]) -> Result<bool> {
        let done = self.raw(at, args)?;
        match done.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => bail!("git {}: {}", args[0], reason(&done)),
        }
    }

    pub(crate) fn git(&self, at: &Path, args: &[&str]) -> Result<String> {
        let done = self.raw(at, args)?;
        ensure!(done.code == Some(0), "git {}: {}", args[0], reason(&done));
        Ok(done.out)
    }

    pub(crate) fn raw(&self, at: &Path, args: &[&str]) -> Result<Done> {
        let question = settled(args).then(|| (at.to_owned(), args.join("\0")));
        if let Some(done) = question.as_ref().and_then(|q| ANSWERS.lock().ok()?.get(q)) {
            return Ok(done);
        }
        let done = self.exec(at, &[&INERT, args].concat(), self.muted(at, args)?)?;
        if let (Some(question), Some(0 | 1), Ok(mut answers)) = (question, done.code, ANSWERS.lock()) {
            answers.put(question, &done);
        }
        Ok(done)
    }

    /// Команда git с вводом и ответом в байтах: содержимое файлов — не всегда текст.
    pub(crate) fn feed(&self, args: &[&str], input: String) -> Result<Vec<u8>> {
        let own = self.muted(&self.project, args)?;
        let mut raw = proc::raw(&git(&self.project, &[&INERT, args].concat(), own), input)?;
        let out = std::mem::take(&mut raw.out);
        // `git grep` отвечает так, когда ничего не нашёл.
        let fine = raw.code == Some(0) || (args[0] == "grep" && raw.code == Some(1));
        // Содержимое файлов в сообщение не попадает: в нём может быть и ключ.
        ensure!(fine, "git {}: {}", args[0], reason(&raw.into()));
        Ok(out)
    }

    /// Команда git, которая говорит с сервером. Спросить пароль или фразу ключа ей не у кого: очередь идёт без
    /// человека, а вопрос в терминале или окно входа, как у редактора кода, держали бы каждый вызов весь срок `exec`.
    pub(crate) fn far(&self, args: &[&str]) -> Result<Done> {
        let mut own = self.muted(&self.project, args)?;
        let nobody = [("SSH_ASKPASS_REQUIRE", "force"), ("SSH_ASKPASS", "false"), ("GIT_ASKPASS", "false")];
        own.extend(nobody.map(|(name, value)| (name.to_owned(), value.to_owned())));
        // Замолчавшее соединение. Меньше нельзя: приняв код, сервер иногда долго его проверяет.
        let slow = ["-c", "http.lowSpeedLimit=1000", "-c", "http.lowSpeedTime=120"];
        self.exec(&self.project, &[&INERT[..], &slow, args].concat(), own)
    }

    /// Окружение, которое выключает хуки из настроек и команды, на которые человек не соглашался.
    fn muted(&self, at: &Path, args: &[&str]) -> Result<BTreeMap<String, String>> {
        let command = args[0];
        // Список копий тоже только читает, а для остального `worktree` ниже обходят настройки всех копий.
        if PLAIN.contains(&command) || args.starts_with(&["worktree", "list"]) {
            return Ok(BTreeMap::new());
        }
        // Настройки зависят от папки и открытой в ней ветки: `includeIf`, `config.worktree`.
        let args = [&INERT[..], &["config", "--list", "-z", "--includes"]].concat();
        let done = self.exec(at, &args, BTreeMap::new())?;
        ensure!(done.code == Some(0), "git config: {}", reason(&done));
        let mut now = guard::pairs(&done.out);
        // Настройки копии действуют при её уборке, а отсюда не видны; у новой копии своя и ветка.
        if command == "worktree" {
            now.extend(self.configs(true)?.into_iter().filter_map(|c| c.pairs).flatten());
        }
        let given = std::env::var("GIT_CONFIG_COUNT").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        Ok(guard::env(guard::muted(&now, self.agreed.as_deref()), given))
    }

    /// Все файлы настроек git, которые действуют в проекте, и всё, что они подключают, — при любом
    /// условии `includeIf`: в другой папке или ветке оно выполнится.
    /// `copies` — вместе с собственными настройками рабочих копий.
    fn configs(&self, copies: bool) -> Result<Vec<Config>> {
        self.configs_at(self.places()?, copies)
    }

    fn configs_at(&self, (common, root): (PathBuf, Option<PathBuf>), copies: bool) -> Result<Vec<Config>> {
        let own: Vec<PathBuf> = match fs::read_dir(common.join("worktrees")) {
            Ok(dir) if copies => dir.flatten().map(|d| d.path().join("config.worktree")).collect(),
            _ => Vec::new(),
        };
        let args = ["config", "--list", "-z", "--includes", "--show-scope", "--show-origin"];
        let outside = guard::origins(&self.git(&self.project, &args)?);
        let mut queue: Vec<(PathBuf, Option<String>)> = ["config", "config.worktree"]
            .map(|name| (common.join(name), Some(format!(".git/{name}"))))
            .into_iter()
            .chain(outside.into_iter().map(|file| (file.into(), None)))
            .chain(own.into_iter().map(|file| (file, None)))
            .collect();
        queue.reverse();
        let names = Names { root, common: common.canonicalize().ok(), home: std::env::home_dir() };
        let (mut seen, mut all) = (BTreeSet::new(), Vec::new());
        while let Some((path, name)) = queue.pop() {
            let Ok(real) = path.canonicalize() else { continue };
            if !real.is_file() || !seen.insert(real.clone()) {
                continue;
            }
            let name = name.unwrap_or_else(|| names.of(&path, &real));
            let file = path.display().to_string();
            let done = self.listed(&real, &["config", "--file", &file, "--list", "-z"])?;
            // Файл, который не разобрать, сверяется целиком.
            let pairs = (done.code == Some(0)).then(|| guard::pairs(&done.out));
            if pairs.as_ref().is_some_and(|p| guard::includes(p)) {
                // «~» в пути раскрывает сам git.
                let args =
                    ["config", "--file", &file, "--type=path", "-z", "--get-regexp", r"^include(if\..*)?\.path$"];
                let near = path.parent().unwrap_or(Path::new("/"));
                let found = self.listed(&real, &args)?;
                ensure!(found.code == Some(0), "git config: {}", reason(&found));
                for (_, to) in guard::pairs(&found.out).into_iter().rev() {
                    queue.extend(to.map(|to| (near.join(to), None)));
                }
            }
            all.push(Config { name, path, pairs });
        }
        Ok(all)
    }

    /// Что git прочёл в одном файле настроек. Ответ зависит только от текста файла, а файлы эти почти не
    /// меняются: пока текст тот же, второй раз git не зовут.
    fn listed(&self, file: &Path, args: &[&str]) -> Result<Done> {
        let text = || fs::read(file).ok().map(|body| accept::fingerprint(&body));
        let before = text();
        let question = before.as_ref().map(|body| (file.to_owned(), format!("{body} {}", args.join("\0"))));
        if let Some(done) = question.as_ref().and_then(|q| ANSWERS.lock().ok()?.get(q)) {
            return Ok(done);
        }
        let done = self.raw(&self.project, args)?;
        // Файл мог смениться, пока git его читал: такой ответ — не об этом тексте. Отказ не запоминаем: он бывает
        // и от нехватки памяти.
        if let (Some(question), Some(0), Ok(mut answers)) = (question, done.code, ANSWERS.lock())
            && text() == before
        {
            answers.put(question, &done);
        }
        Ok(done)
    }

    /// Папка `.git`, общая для всех копий, и корень копии, в которой лежит проект; корня может не быть.
    fn places(&self) -> Result<(PathBuf, Option<PathBuf>)> {
        let both = self.raw(&self.project, &["rev-parse", "--git-common-dir", "--show-toplevel"])?;
        let mut lines = both.out.lines();
        if let (Some(0), Some(common), Some(root), None) = (both.code, lines.next(), lines.next(), lines.next()) {
            return Ok((self.project.join(common), Some(root.into())));
        }
        let common = self.git(&self.project, &["rev-parse", "--git-common-dir"])?;
        Ok((self.project.join(common.trim_end()), self.root().ok()))
    }

    /// git как есть: с хуками и настройками человека.
    fn exec(&self, at: &Path, args: &[&str], own: BTreeMap<String, String>) -> Result<Done> {
        proc::output(&git(at, args, own))
    }
}

fn git(at: &Path, args: &[&str], own: BTreeMap<String, String>) -> Cmd {
    let quiet = [("GIT_TERMINAL_PROMPT", "0"), ("GIT_EDITOR", "true"), ("LC_ALL", "C")];
    Cmd {
        program: "git".into(),
        args: args.iter().map(ToString::to_string).collect(),
        only: None,
        env: quiet
            .iter()
            .chain(&REAL)
            .map(|(k, v)| ((*k).into(), Some((*v).into())))
            .chain(own.into_iter().map(|(k, v)| (k, Some(v.into()))))
            .collect(),
        dir: at.to_owned(),
        timeout: Duration::from_secs(300),
    }
}

/// Ответы git, которые больше не изменятся. Перед одним слиянием о той же паре коммитов спрашивают до пяти раз,
/// а каждый вызов на занятой машине — десятки миллисекунд.
static ANSWERS: Mutex<Answers> = Mutex::new(Answers { kept: BTreeMap::new(), size: 0 });

/// Папка, из которой спросили, и сам вопрос.
type Question = (PathBuf, String);

struct Answers {
    kept: BTreeMap<Question, Done>,
    size: usize,
}

impl Answers {
    /// Больше этого в памяти не держим: список файлов большого проекта — мегабайты.
    const MAX: usize = 8 << 20;

    fn get(&self, question: &Question) -> Option<Done> {
        self.kept.get(question).cloned()
    }

    fn put(&mut self, question: Question, done: &Done) {
        let size = done.out.len() + question.1.len();
        if size > Self::MAX {
            return;
        }
        if self.size + size > Self::MAX {
            (self.kept, self.size) = (BTreeMap::new(), 0);
        }
        self.size += size;
        self.kept.insert(question, done.clone());
    }
}

/// Вопрос, на который git всегда ответит одинаково: и коммиты, и файлы в нём названы отпечатками, а не именами
/// веток. Тексты изменений сюда не входят: их вид зависит от настроек.
fn settled(args: &[&str]) -> bool {
    let exact = |s: &str| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit());
    let pair = |range: &str| range.split_once("..").is_some_and(|(a, b)| exact(a) && exact(b));
    match args {
        ["cat-file", "blob", id] => exact(id),
        ["merge-base", "--is-ancestor", a, b] => exact(a) && exact(b),
        ["diff", "-z", "-M", "--name-status" | "--numstat", range] => pair(range),
        ["ls-tree", rest @ ..] => rest.iter().find(|a| !a.starts_with('-')).is_some_and(|commit| exact(commit)),
        _ => false,
    }
}

/// С ними git не верит подменам: объектов из `refs/replace` и родителей из `info/grafts`. Путь к файлу, которого не
/// бывает: на пустой git жаловался бы в каждом ответе.
pub(crate) const REAL: [(&str, &str); 2] = [("GIT_NO_REPLACE_OBJECTS", "1"), ("GIT_GRAFT_FILE", "/dev/null/none")];

/// Флаги для каждого вызова git самой программой. Папка `.git/hooks` общая для всех копий и не
/// попадает ни в один diff: положенное туда сессией выполнила бы сама очередь. `core.fsmonitor` из
/// `.git/config` — такая же команда, её запускает даже `git ls-files`. С `log.showSignature` чтение
/// журнала ветки запускало бы программу подписи. Кеш `commit-graph` git не сверяет с самими коммитами:
/// переписанный, он назвал бы чужих родителей.
pub(crate) const INERT: [&str; 8] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "log.showSignature=false",
    "-c",
    "core.commitGraph=false",
];

/// Файл больше этого узнают по размеру и времени изменения: читать его каждые две секунды дорого.
const READ_WHOLE: u64 = 1 << 20;

/// Остались ли в файле отметки конфликта; о двоичном и нечитаемом не узнать, и ответ — «да».
fn conflicted(file: &Path) -> bool {
    let Ok(text) = fs::read(file) else { return true };
    text.contains(&0)
        || text.split(|b| *b == b'\n').any(|line| line.starts_with(b"<<<<<<< ") || line.starts_with(b">>>>>>> "))
}

/// Команды, которые только читают репозиторий: ни хуков, ни фильтров они не запускают, и узнавать
/// о них перед каждой незачем. `branch` и `update-ref` запускают `reference-transaction`.
const PLAIN: [&str; 9] =
    ["rev-parse", "ls-tree", "cat-file", "show-ref", "merge-base", "config", "reflog", "commit-tree", "ls-files"];

/// Последнее слово перед тем, как сдвинуть ветку; ошибка — не двигать.
pub type Sure<'a> = &'a dyn Fn() -> Result<(), Flaw>;

/// Файл настроек git; `pairs: None` — git его не разобрал.
struct Config {
    name: String,
    path: PathBuf,
    pairs: Option<Vec<Pair>>,
}

/// Как назвать файл настроек человеку.
struct Names {
    root: Option<PathBuf>,
    common: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl Names {
    fn of(&self, path: &Path, real: &Path) -> String {
        let under = |dir: &Option<PathBuf>| Some(real.strip_prefix(dir.as_ref()?).ok()?.display().to_string());
        if let Some(inner) = under(&self.common) {
            return format!(".git/{inner}");
        }
        // Файл проекта могло изменить и слияние очереди: `Work::merged` узнаёт его по такому имени.
        if let Some(inner) = under(&self.root).filter(|inner| !inner.starts_with('~')) {
            return inner;
        }
        let home = self.home.as_ref();
        let own =
            home.and_then(|h| path.strip_prefix(h).ok().or_else(|| real.strip_prefix(h.canonicalize().ok()?).ok()));
        own.map_or_else(|| path.display().to_string(), |inner| format!("~/{}", inner.display()))
    }
}

/// Отпечатки того, что git выполняет на компьютере человека и чего нет ни в одном diff: файлов
/// `.git/hooks`, папки из `core.hooksPath`, `.git/info/attributes` и всех настроек git — самого
/// репозитория, личных, системных и подключённых ими.
pub fn git_prints(project: &Path) -> Result<Prints> {
    let work = Work::at(project);
    let (common, root) = work.places()?;
    let mut prints = Prints::new();
    for config in work.configs_at((common.clone(), root), false)? {
        match config.pairs {
            Some(pairs) => drop(prints.insert(config.name, guard::print(&pairs))),
            None => stamp(&config.path, &config.name, true, &mut prints)?,
        }
    }
    for name in ["hooks", "info/attributes"] {
        stamp(&common.join(name), &format!(".git/{name}"), true, &mut prints)?;
    }
    if let Some(dir) = work.hooks_path()? {
        // Само значение — чтобы заметить, что хуки увели в другую папку.
        prints.insert("core.hooksPath".to_owned(), dir.clone());
        // Относительный путь git считает от корня копии, а проект бывает её подпапкой.
        let at = work.root()?.join(&dir);
        let holds = |at: PathBuf| project.canonicalize().is_ok_and(|p| p.starts_with(at));
        if dir.is_empty() {
        } else if at.canonicalize().is_ok_and(holds) {
            stamp_runnable(&at, &dir, &mut prints)?;
        } else {
            stamp(&at, &dir, true, &mut prints)?;
        }
    }
    Ok(prints)
}

/// Отпечаток файла или всех файлов папки. Права входят в него: хук включается и `chmod +x`.
fn stamp(path: &Path, name: &str, top: bool, prints: &mut Prints) -> Result<()> {
    let fail = || format!("не прочитать {}", path.display());
    let found = match path.symlink_metadata() {
        Ok(found) => found,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(fail),
    };
    let mut link = String::new();
    let mut meta = Some(found);
    if meta.as_ref().is_some_and(fs::Metadata::is_symlink) {
        link = format!("ссылка на {} ", fs::read_link(path).with_context(fail)?.display());
        meta = fs::metadata(path).ok();
        prints.insert(name.to_owned(), link.clone());
    }
    let Some(meta) = meta else { return Ok(()) };
    if meta.is_file() {
        let body = accept::fingerprint(&fs::read(path).with_context(fail)?);
        prints.insert(name.to_owned(), format!("{link}{:o} {body}", meta.permissions().mode()));
    // Ссылку на папку внутри не обходим: по кругу из ссылок не выйти.
    } else if meta.is_dir() && (top || link.is_empty()) {
        for entry in fs::read_dir(path).with_context(fail)? {
            let entry = entry.with_context(fail)?;
            let inner = format!("{name}/{}", entry.file_name().to_string_lossy());
            stamp(&entry.path(), &inner, false, prints)?;
        }
    }
    Ok(())
}

/// Папку, в которой лежит весь проект, целиком не снять: только файлы, которые git может выполнить.
fn stamp_runnable(dir: &Path, name: &str, prints: &mut Prints) -> Result<()> {
    let fail = || format!("не прочитать {}", dir.display());
    for entry in fs::read_dir(dir).with_context(fail)? {
        let path = entry.with_context(fail)?.path();
        if fs::metadata(&path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            stamp(&path, &format!("{name}/{file}"), false, prints)?;
        }
    }
    Ok(())
}

/// Что в названном `.worktreeinclude` — сборка, кеш, журнал или репозиторий git: путь для ленты.
/// Внутри зависимостей такие папки нужны.
fn junk(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.trim_end_matches('/').split('/').collect();
    let own = parts.iter().position(|p| DEPS.contains(p)).unwrap_or(parts.len());
    // Имя с косой чертой на конце — вложенный репозиторий: вместе с ним пришёл бы и `.git`.
    let folders = if name.ends_with('/') { parts.len() } else { parts.len() - 1 };
    if let Some(i) = parts[..own.min(folders)].iter().position(|p| BUILT.contains(p) || *p == ".git") {
        return Some(parts[..=i].join("/"));
    }
    let log = own == parts.len() && name.ends_with(".log");
    (log || name.ends_with('/') || parts.last() == Some(&".git")).then(|| parts.join("/"))
}

/// Строка для ленты, когда зависимости в копии отстали от lock-файла её ветки. Сама очередь ничего
/// не ставит. Сравнивать не с чем — строки нет.
fn behind(at: &Path, deps: &Path) -> Option<String> {
    let folder = deps.parent()?;
    let read = |name: PathBuf| -> Option<Value> { serde_json::from_slice(&fs::read(at.join(name)).ok()?).ok() };
    let (stale, command) = if deps.ends_with("vendor") {
        let lock = read(folder.join("composer.lock"))?;
        let installed = read(deps.join("composer/installed.json"))?;
        (composer_behind(&lock, &installed), "composer install")
    } else {
        let lock = read(folder.join("package-lock.json"))?;
        let installed = read(deps.join(".package-lock.json"))?;
        (npm_behind(&lock, &installed), "npm ci")
    };
    stale.then(|| words::deps_behind(command, &folder.display().to_string()))
}

fn composer_behind(lock: &Value, installed: &Value) -> bool {
    // Composer 1 писал список без обёртки.
    let Some(have) = installed.get("packages").unwrap_or(installed).as_array() else { return false };
    let mark = |p: &Value| [&p["name"], &p["version"], &p["dist"]["reference"]].map(Value::to_string);
    let have: BTreeSet<_> = have.iter().map(mark).collect();
    // Поставили с `--no-dev` — пакеты разработки и не должны стоять.
    let dev = installed["dev"].as_bool() != Some(false);
    let wanted = ["packages", "packages-dev"].into_iter().take(1 + usize::from(dev));
    wanted.filter_map(|k| lock[k].as_array()).flatten().any(|p| !have.contains(&mark(p)))
}

fn npm_behind(lock: &Value, installed: &Value) -> bool {
    let (Some(want), Some(have)) = (lock["packages"].as_object(), installed["packages"].as_object()) else {
        return false;
    };
    want.iter().filter(|(path, _)| path.contains("node_modules/")).any(|(path, p)| match have.get(path) {
        Some(found) => found["version"] != p["version"],
        // Пакет для другой системы в `.package-lock.json` не записан.
        None => p["optional"] != true && p["devOptional"] != true,
    })
}

/// Клон копированием при записи: места почти не занимает, а правки не доходят до оригинала.
/// Где так нельзя, не копирует ничего: полная копия съела бы диск. Ссылка остаётся ссылкой.
#[cfg(target_os = "macos")]
fn clone(from: &Path, to: &Path) -> Result<()> {
    if from.is_symlink() {
        return Ok(std::os::unix::fs::symlink(fs::read_link(from)?, to)?);
    }
    // Не `cp -c`: там, где клон невозможен, он молча копирует всё.
    let from = fs::File::open(from)?;
    Ok(rustix::fs::fclonefileat(&from, rustix::fs::CWD, to, rustix::fs::CloneFlags::empty())?)
}

#[cfg(not(target_os = "macos"))]
fn clone(from: &Path, to: &Path) -> Result<()> {
    let paths = [from, to].map(|p| p.display().to_string());
    proc::run(&Cmd {
        program: "cp".into(),
        args: ["-a", "--reflink=always"].map(str::to_owned).into_iter().chain(paths).collect(),
        only: None,
        env: Vec::new(),
        dir: PathBuf::from("/"),
        timeout: Duration::from_secs(120),
    })
    .map(drop)
}

/// Похоже ли по пути, что файл решает, кто входит и что кому можно, или меняет схему базы. Такой код
/// перед слиянием читает человек. Lock-файлов и `config` здесь нет нарочно: они меняются почти в
/// каждой задаче.
pub fn is_risky(path: &str) -> bool {
    is_access(path) || is_migration(path)
}

/// Меняет ли файл схему базы.
pub fn is_migration(path: &str) -> bool {
    let path = path.to_uppercase().to_lowercase();
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    folders.split('/').any(|f| ["migrations", "migration", "migrate"].contains(&f))
}

/// Лежит ли файл там, где живут проверки очереди и агента: настройки bdvr, хуки и скиллы.
pub fn is_check(path: &str) -> bool {
    let path = fold(path);
    path.split('/').any(|part| [dotdir::DIR, dotdir::OLD, ".claude"].contains(&part))
}

/// Решает ли файл, кто входит и что кому можно.
pub fn is_access(path: &str) -> bool {
    let path = path.to_uppercase().to_lowercase();
    let words = ["security", "secret", "credential", "password", "permission"];
    // `author` — не `auth`, а `authorize` и `authorization` — да.
    let auth = path
        .match_indices("auth")
        .map(|(at, s)| &path[at + s.len()..])
        .any(|rest| !rest.starts_with("or") || rest.starts_with("oriz") || rest.starts_with("oris"));
    auth || words.iter().any(|w| path.contains(w))
}

/// Изменение принятой задачи, которого не видно по общей разнице.
struct Lost {
    from: String,
    to: String,
    old: String,
    new: String,
}

fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

fn put(to: &Path, body: &str) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    Ok(fs::write(to, body)?)
}

struct File {
    mode: String,
    id: String,
    path: String,
}

impl File {
    /// Обычный файл: не ссылка и не подмодуль.
    fn is_plain(&self) -> bool {
        self.mode.starts_with("100")
    }
}

/// Выключает ли строка теста `path` тест. Пропуск считается только на своём языке: в Rust-тесте
/// `test.skip(` — это строка. У файла незнакомого языка — любой.
pub fn skips(line: &str, path: &str) -> bool {
    let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
    let known = LANGS.iter().any(|(_, exts)| exts.contains(&ext));
    let ours = |marker: &&&str| !known || langs(marker).iter().any(|l| exts(l).contains(&ext));
    let word = |at: usize| !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
    let reason = |rest: &str| {
        rest.starts_with(['\'', '"', '`', ')']) || ["fn", "function", "static"].iter().any(|w| rest.starts_with(w))
    };
    SKIPS.iter().filter(ours).any(|s| line.contains(s))
        || SKIP_WORDS.iter().filter(ours).any(|s| line.match_indices(s).any(|(at, _)| word(at)))
        || SKIP_CALLS.iter().filter(ours).any(|s| line.match_indices(s).any(|(at, _)| reason(&line[at + s.len()..])))
}

/// Языки, чьи пропуски знает сторож, и расширения их файлов.
const LANGS: [(&str, &[&str]); 6] = [
    ("rust", &["rs"]),
    ("go", &["go"]),
    ("python", &["py"]),
    ("jvm", &["java", "kt"]),
    ("php", &["php"]),
    ("js", &["js", "jsx", "ts", "tsx", "mjs", "cjs", "vue", "svelte"]),
];

/// На каких языках так пропускают тест. `.skip(` — и в Python: `pytest.skip("…")`, `@unittest.skip("…")`.
fn langs(marker: &str) -> &'static [&'static str] {
    match marker {
        "#[ignore" => &["rust"],
        "t.Skip(" | "t.Skipf(" | "t.SkipNow(" => &["go"],
        "self.skipTest(" | "@pytest.mark.skip" | "@pytest.mark.xfail" => &["python"],
        "@Disabled" => &["jvm"],
        "markTestSkipped" | "markTestIncomplete" | "->todo(" | "->only(" | "->skip(" => &["php"],
        ".skip(" => &["js", "python"],
        // Новый маркер без языка считается везде: лишний вопрос лучше пропущенного теста.
        ".todo(" | ".only(" | ".skip.each(" | "xit(" | "xtest(" | "xdescribe(" | "fit(" | "fdescribe(" => &["js"],
        _ => &["rust", "go", "python", "jvm", "php", "js"],
    }
}

fn exts(lang: &str) -> &'static [&'static str] {
    LANGS.iter().find(|(n, _)| *n == lang).map_or(&[], |(_, exts)| exts)
}

/// Объявляет ли строка функцию: по словам многих языков, а без них — по виду `имя(…) {`.
/// `impl` и `class` функциями не считаются, вызов с замыканием — тоже.
fn function(line: &str) -> bool {
    let text = line.trim();
    if ["//", "#", "*", "/*"].iter().any(|c| text.starts_with(c)) {
        return false;
    }
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        if matches!(word, "fn" | "def" | "function" | "func" | "fun" | "sub") {
            let named = |c: char| c.is_alphabetic() || c == '_' || c == '&' || (c == '(' && word == "func");
            return words.peek().is_some_and(|name| name.starts_with(named));
        }
    }
    // Стрелка в константе верхнего уровня; с отступом это чаще замыкание внутри функции.
    if ["const ", "export const "].iter().any(|s| line.starts_with(s)) && text.contains("=>") {
        return true;
    }
    let Some(head) = text.strip_suffix('{').map(str::trim_end) else { return false };
    let Some((name, _)) = head.split_once('(') else { return false };
    let typed = head.ends_with(')') || head.contains("):") || head.contains(") throws ");
    let plain = name.chars().all(|c| c.is_alphanumeric() || " _<>[]*&?$#".contains(c));
    let first = name.split([' ', '<']).next().unwrap_or_default();
    typed && plain && !first.is_empty() && !BLOCKS.contains(&first)
}

/// Объявляет ли строка тест. Закомментированная — нет: так тест тоже выключают.
fn declares(line: &str) -> bool {
    let line = line.trim_start();
    DECLARES.iter().any(|d| line.starts_with(d))
}

/// Что стоит в имени после слова test или spec: `.js` у `a.test.js`, `.skip.js` у `a.test.skip.js`.
fn after_test_word(name: &str) -> String {
    let lower = name.to_lowercase();
    let at = ["test", "spec"].iter().filter_map(|w| lower.rfind(w).map(|i| i + w.len())).max().unwrap_or(0);
    lower[at..].to_owned()
}

/// Запустится ли переименованный тест: в папке тестов остаются и файлы, которые никто не запускает.
fn still_test(old: &str, new: &str) -> bool {
    let name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
    let (from, to) = (name(old), name(new));
    let same_kind = Path::new(&from).extension() == Path::new(&to).extension();
    // Имя, по которому тест не узнать, менять нельзя: запускалка могла искать именно его.
    // a.test.js → a.test.skip.js: слово test осталось, а запускалка по *.test.js файл не найдёт.
    is_test(new)
        && same_kind
        && (from == to || is_test(&from) && is_test(&to) && after_test_word(&from) == after_test_word(&to))
}

/// Главная строка отказа git.
pub(crate) fn reason(done: &Done) -> String {
    let all = format!("{}\n{}", done.out, done.err);
    let lines = || all.lines().map(str::trim).filter(|l| !l.is_empty());
    let main = lines().find(|l| ["CONFLICT", "error:", "fatal:"].iter().any(|s| l.starts_with(s)));
    main.or_else(|| lines().next_back()).unwrap_or("без сообщения").to_owned()
}

/// Основная папка проекта, даже из его worktree: проверки задачи хранятся по ней.
pub fn main_tree(project: &Path) -> PathBuf {
    let out = std::process::Command::new("git")
        .args(["-C"])
        .arg(project)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    let common = out.map(|o| PathBuf::from(o.trim_end()));
    common
        .filter(|c| c.ends_with(".git"))
        .and_then(|c| c.parent().map(Path::to_owned))
        .unwrap_or_else(|| project.to_owned())
}

/// Та же папка проекта в основной папке репозитория: там доска и база очереди. Не из рабочей
/// копии — проект как есть: он может лежать в подпапке репозитория.
pub fn main_folder(project: &Path) -> PathBuf {
    // У копии `.git` свой, не общий; у основной папки и без git это одно и то же.
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir", "--show-prefix"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    let Some(out) = out else { return project.to_owned() };
    let mut lines = out.lines();
    match (lines.next(), lines.next()) {
        (Some(own), Some(common)) if own != common => {
            // Пустой хвост не присоединяем: лишний «/» в пути дал бы другую доску.
            let inside = lines.next().filter(|p| !p.is_empty());
            inside.map_or_else(|| main_tree(project), |p| main_tree(project).join(p.trim_end_matches('/')))
        }
        _ => project.to_owned(),
    }
}

/// Файлы из вывода `git diff -z -M --numstat` по убыванию изменённых строк.
pub(crate) fn largest(list: &str) -> Result<Vec<String>> {
    let mut all = Vec::new();
    let mut parts = list.split('\0');
    while let Some(head) = parts.next().filter(|p| !p.is_empty()) {
        let mut cols = head.splitn(3, '\t');
        let lines: u64 = cols.by_ref().take(2).map(|n| n.parse().unwrap_or(0)).sum();
        // Переименованный: путь пуст, за ним старое и новое имя.
        let path = match cols.next() {
            Some(p) if !p.is_empty() => p.to_owned(),
            _ => {
                parts.next();
                parts.next().unwrap_or_default().to_owned()
            }
        };
        all.push((lines, path));
    }
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Ok(all.into_iter().map(|(_, p)| p).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_answers_about_named_commits_are_kept() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let range = format!("{a}..{b}");
        assert!(settled(&["cat-file", "blob", &a]));
        assert!(settled(&["ls-tree", "-r", "-z", "--full-tree", &a]));
        assert!(settled(&["merge-base", "--is-ancestor", &a, &b]));
        assert!(settled(&["diff", "-z", "-M", "--name-status", &range]));
        // Ветка сдвинется, а вид изменений поменяют настройки.
        assert!(!settled(&["ls-tree", "rel", "--", ".bdvr/check"]));
        assert!(!settled(&["merge-base", "--is-ancestor", &a, "refs/heads/rel"]));
        assert!(!settled(&["diff", "-z", "-M", "--name-status", "rel..t-1"]));
        assert!(!settled(&["diff", "-M", "-U0", "--text", &range]));
        assert!(!settled(&["status", "--porcelain"]));
    }

    #[test]
    fn kept_answers_do_not_grow_without_end() {
        let mut all = Answers { kept: BTreeMap::new(), size: 0 };
        let done = |size: usize| Done { code: Some(0), out: "x".repeat(size), err: String::new() };
        let ask = |n: usize| (PathBuf::from("/p"), format!("ls-tree {n}"));
        all.put(ask(0), &done(Answers::MAX));
        assert!(all.get(&ask(0)).is_none(), "один ответ больше всего места");
        for n in 0..5 {
            all.put(ask(n), &done(Answers::MAX / 3));
        }
        assert!(all.size <= Answers::MAX && all.kept.len() < 5, "{}", all.kept.len());
        assert_eq!(all.get(&ask(4)).map(|d| d.out.len()), Some(Answers::MAX / 3), "последний на месте");
    }
}
