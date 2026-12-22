//! Что происходит с работой, когда агент закончил: проверить, влить, закрыть задачу, убрать.
//! Модель здесь не нужна, поэтому агенту возвращается только то, что он должен исправить.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::accept::{self, Answer, Prints};
use crate::ending::SCRIPT;
use crate::environ;
use crate::proc::{self, Cmd};
use crate::review::{self, Finding, Look, Past, Seen};
use crate::rules;
use crate::work::{self, Cut, Range, Tips, Work};

/// Проверка проекта перед слиянием: её пишет человек.
pub(crate) const CHECK: &str = ".bdv/check";

const CHECK_TIME: Duration = Duration::from_secs(20 * 60);

/// Сколько последних строк вывода видит агент: ошибка в конце, а остальное он оплатил бы.
const CHECK_TAIL: usize = 40;
const ACCEPT_TAIL: usize = 15;

/// Сколько раз начинать заново, если общую ветку сдвинули, пока шла проверка.
const RACES: usize = 3;

/// Что не дало влить работу.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "flaw", rename_all = "snake_case")]
pub enum Flaw {
    Uncommitted {
        files: String,
    },
    /// Общая ветка влита в работу с конфликтами; слияние оставлено в рабочей копии.
    Conflict {
        files: String,
    },
    /// В работу влит новый код общей ветки, и он менял те же файлы.
    NewCode {
        #[serde(default)]
        files: String,
    },
    /// Пока шла проверка, работа изменилась: проверено не то.
    Moved {
        files: String,
    },
    /// Тестов станет меньше или изменятся настройки проверок. Бывает нужно, но решать это не тому,
    /// кого они проверяют: за два месяца в ai-getaway тесты удаляли 2 коммита из 767.
    TestsCut {
        tests: Vec<String>,
    },
    /// Не прошла проверка проекта; `code: None` — не уложилась в срок.
    Check {
        code: Option<i32>,
        tail: String,
    },
    /// Нет поведения, которое обещает задача.
    Accept {
        what: String,
    },
    /// Взгляд со стороны нашёл дефекты.
    Review {
        findings: Vec<String>,
    },
    /// Взгляд со стороны стоил денег, но ответа не дал: влить без него или нет, решает человек.
    Unseen {
        error: String,
    },
    /// Посмотреть со стороны не вышло из-за лимита, сети или сервера: попробовать позже.
    NoReview {
        error: String,
    },
    /// Задача меняет проверку проекта: проверяемый не правит проверку себе.
    CheckChanged,
    /// Общая ветка открыта у человека, и его незакоммиченные файлы мешают.
    UserFiles,
    /// Приёмочные проверки не те, что были при запуске сессии; `mark` — каковы они теперь.
    ChecksChanged {
        names: Vec<String>,
        mark: String,
    },
    /// `.git/hooks` или `.git/config` не те, что были при запуске сессии: git выполняет их у
    /// человека, а в diff их нет. `mark` — каковы они теперь.
    GitChanged {
        names: Vec<String>,
        mark: String,
    },
    /// Сломана сама приёмочная проверка.
    AcceptBroken {
        what: String,
    },
    /// Не смог git, bd или диск.
    Failed {
        error: String,
    },
}

impl Flaw {
    /// Исправит ли это агент; остальное решает человек.
    pub fn for_agent(&self) -> bool {
        // Код выше 128 — проверку оборвал сигнал: память, сбой, kill. Кода агента это не судит.
        if let Self::Check { code: Some(code), .. } = self {
            return *code <= 128;
        }
        !matches!(
            self,
            Self::TestsCut { .. }
                | Self::CheckChanged
                | Self::UserFiles
                | Self::ChecksChanged { .. }
                | Self::GitChanged { .. }
                | Self::AcceptBroken { .. }
                | Self::Unseen { .. }
                | Self::NoReview { .. }
                | Self::Failed { .. }
        )
    }
}

impl From<anyhow::Error> for Flaw {
    fn from(e: anyhow::Error) -> Self {
        Self::Failed { error: format!("{e:#}") }
    }
}

const PAST: &str = "review.json";
const SHOWN: &str = "settings.json";

/// Задача закрыта. Откроют снова — это будет другая работа: счёт взглядов и согласия на настройки
/// начинаются заново. `logs` — папка проверок задачи.
pub fn forget(logs: &Path) {
    let _ = fs::remove_file(logs.join(PAST));
    let _ = fs::remove_file(logs.join(SHOWN));
}

/// Что именно проверяли: дерево кода и содержимое файла команды. Прошедшее второй раз не запускают.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    pub tree: String,
    pub script: String,
}

/// Строка о повторе, которого не было: `what` — «проверка проекта» или «полный прогон».
pub(crate) fn again(what: &str, at: &str) -> String {
    format!("{what}: то же дерево уже проверено в {at}, повтор не нужен")
}

/// Всё, что вне git и проверок.
pub trait Outside {
    /// Сказать человеку, чем закончился шаг.
    fn say(&self, text: &str);
    fn close(&self, issue: &str) -> Result<()>;
    /// Убрать Docker рабочей копии; возвращает имена убранного.
    fn undock(&self, copy: &Path) -> Result<Vec<String>>;
    /// Посмотреть работу со стороны.
    fn review(&self, look: &Look) -> Result<Seen, Flaw>;
    /// Завести задачу о дефекте, который был и до этой работы; возвращает её ID.
    fn found(&self, finding: &Finding) -> Result<String>;
    /// В какой задаче это уже прошло. Не прошедшее не вспоминают.
    fn proven(&self, proof: &Proof) -> Option<String>;
    /// Записать, чем кончился запуск.
    fn prove(&self, proof: &Proof, passed: bool);
    /// Человек согласился с новыми проверками: впредь сверять с этими отпечатками.
    fn reseal(&self, prints: &Prints);
    /// То же о `.git/hooks` и `.git/config`.
    fn reseal_git(&self, prints: &Prints);
    /// Очередь влила это в общую ветку.
    fn forwarded(&self, range: Range);
    /// Всё, что она влила раньше, от старого к новому.
    fn ranges(&self) -> Vec<Range>;
}

/// Работа одной задачи, которую пора довести до конца.
#[derive(Debug, Clone)]
pub struct Finish {
    pub project: PathBuf,
    /// `None` — общей ветки нет, задачу делали прямо в папке проекта.
    pub work: Option<Work>,
    pub issue: String,
    /// Папка приёмочных проверок всех проектов.
    pub accept: PathBuf,
    /// Куда писать полный вывод шагов.
    pub logs: PathBuf,
    /// На что человек уже согласился: удалённые и пропущенные тесты, изменённые настройки проверок,
    /// работа без взгляда со стороны.
    pub agreed: Vec<String>,
    /// Просят ли метки задачи смотреть работу со стороны, прежде чем влить. Без них смотрят ту,
    /// что тронула путь входа, доступа или миграции.
    pub review: bool,
    /// Отпечатки приёмочных проверок на момент запуска сессии; `None` — их не запоминали.
    pub sealed: Option<Prints>,
    /// Отпечатки `.git/hooks` и `.git/config` на тот же момент (`work::git_prints`).
    pub git: Option<Prints>,
}

impl Finish {
    /// Доводит работу до закрытой задачи. Повтор после сбоя безопасен: влитое вливается снова
    /// без следа.
    pub fn run(&self, out: &dyn Outside) -> Result<(), Flaw> {
        fs::create_dir_all(&self.logs).with_context(|| format!("не создать {}", self.logs.display()))?;
        // До первой команды git: настройки репозитория решают, что ещё она выполнит.
        self.untouched(out)?;
        let Some(work) = &self.work else {
            self.accept(&self.project, None, out)?;
            return Ok(out.close(&self.issue)?);
        };
        self.merge(work, out)?;
        out.close(&self.issue)?;
        forget(&self.logs);
        // Работа влита и задача закрыта: оставшийся мусор — не повод звать человека.
        match out.undock(&work.dir(&self.issue)) {
            Ok(names) if names.is_empty() => {}
            Ok(names) => out.say(&format!("убран Docker задачи: {}", names.join(", "))),
            Err(e) => out.say(&format!("Docker задачи не убран: {e:#}")),
        }
        if let Err(e) = work.tidy(&self.issue) {
            out.say(&format!("рабочая копия осталась: {e:#}"));
        }
        Ok(())
    }

    fn merge(&self, work: &Work, out: &dyn Outside) -> Result<(), Flaw> {
        let copy = work.dir(&self.issue);
        for _ in 0..RACES {
            let tips = work.settle(&self.issue)?;
            let cut = self.unagreed(work, &tips)?;
            if !cut.is_empty() {
                return Err(Flaw::TestsCut { tests: cut });
            }
            let Ok(check) = work.shared_file(&tips, CHECK)? else { return Err(Flaw::CheckChanged) };
            // Список переменных — тоже часть проверок: своей строкой задача выдала бы себе токен.
            if work.shared_file(&tips, SCRIPT)?.is_err() || work.shared_file(&tips, environ::FILE)?.is_err() {
                return Err(Flaw::CheckChanged);
            }
            if let Some(script) = check {
                self.check(work, &script, &copy, out)?;
            }
            self.accept(&copy, Some(&work.into), out)?;
            self.look(work, &tips, &copy, out)?;
            // Проверки шли минуты: вливается только то, что они видели.
            let files = work.dirty(&copy)?;
            if !files.is_empty() || work.tips(&self.issue)?.task != tips.task {
                return Err(Flaw::Moved { files });
            }
            // Проверка проекта выполняет код задачи: он мог дотянуться до хуков уже после сверки.
            self.untouched(out)?;
            let before = tips.into.clone();
            if work.forward(&tips)? {
                // Повтор после обрыва: общая ветка уже на работе, второй строки о слиянии не нужно.
                if before != tips.task {
                    out.forwarded((before.clone(), tips.task.clone()));
                    out.say(&format!("влита в {}: {}..{}", work.into, &before[..8], &tips.task[..8]));
                }
                // Для записки следующей задаче: рабочая копия сейчас уйдёт, а с ней и ветка.
                if let Ok(files) = work.by_size(&tips) {
                    let _ = fs::write(self.touched(), files.join("\n"));
                }
                self.unseen(work, &tips, out);
                return Ok(());
            }
        }
        Err(Flaw::Failed { error: format!("ветку {} всё время кто-то двигает", work.into) })
    }

    fn untouched(&self, out: &dyn Outside) -> Result<(), Flaw> {
        let Some(sealed) = &self.git else { return Ok(()) };
        let now = work::git_prints(&self.project)?;
        let mut names = Vec::new();
        let ranges = out.ranges();
        for name in accept::differ(sealed, &now) {
            // Хуки под git меняет и сама очередь, вливая соседнюю задачу.
            if !self.work.as_ref().map_or(Ok(false), |w| w.merged(&name, &ranges))? {
                names.push(name);
            }
        }
        if !names.is_empty() {
            // Только о названных файлах: чужое слияние не должно отменять согласие.
            let said = names.iter().map(|n| (n.clone(), now.get(n).cloned().unwrap_or_default())).collect();
            let mark = format!("git {}", accept::mark(&said));
            if !self.agreed.contains(&mark) {
                return Err(Flaw::GitChanged { names, mark });
            }
            out.reseal_git(&now);
        }
        Ok(())
    }

    /// Проверка проекта, взятая из общей ветки: в своей агент мог бы её ослабить.
    fn check(&self, work: &Work, script: &str, at: &Path, out: &dyn Outside) -> Result<(), Flaw> {
        // Скрипт, читающий BDV_TASK или BDV_INTO, при том же тексте проверяет разное: полный
        // прогон этих переменных не получает. Такую проверку не записываем и не вспоминаем.
        let tree = if script.contains("BDV_") { None } else { work.clean_tree(at)? };
        let proof = tree.map(|tree| Proof { tree, script: script.to_owned() });
        if let Some(done) = proof.as_ref().and_then(|p| out.proven(p)) {
            out.say(&again("проверка проекта", &done));
            return Ok(());
        }
        // Вне рабочей копии: там файл подменили бы, пока он выполняется.
        let file = self.logs.join("check.sh");
        fs::write(&file, script).context("не записать проверку проекта")?;
        let log = self.logs.join("check.log");
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![file.display().to_string()],
            only: Some(environ::added(&self.project)),
            env: self.env(Some(&work.into)).into_iter().map(|(k, v)| (k, Some(v.into()))).collect(),
            dir: at.to_owned(),
            timeout: CHECK_TIME,
        };
        let since = Instant::now();
        let code = proc::logged(&cmd, &log)?;
        out.say(&format!("проверка проекта: {}, {} с", verdict(code), since.elapsed().as_secs()));
        // Дерево стало другим, пока шла проверка, — неизвестно, что именно она видела.
        if let Some(proof) = proof
            && work.clean_tree(at)?.as_ref() == Some(&proof.tree)
        {
            out.prove(&proof, code == Some(0));
        }
        if code == Some(0) { Ok(()) } else { Err(Flaw::Check { code, tail: tail(&log, CHECK_TAIL) }) }
    }

    fn accept(&self, at: &Path, into: Option<&str>, out: &dyn Outside) -> Result<(), Flaw> {
        let checks = accept::list(&self.accept, &self.project, &self.issue)?;
        // До пустоты списка: удалённые все до одной — тоже правка.
        if let Some(sealed) = &self.sealed {
            let now = accept::prints(&checks);
            let names = accept::differ(sealed, &now);
            if !names.is_empty() {
                let mark = accept::mark(&now);
                if !self.agreed.contains(&mark) {
                    return Err(Flaw::ChecksChanged { names, mark });
                }
                out.reseal(&now);
            }
        }
        if checks.is_empty() {
            return Ok(());
        }
        let since = Instant::now();
        let (mut missing, mut broken) = (Vec::new(), Vec::new());
        for c in &checks {
            let log = self.logs.join(format!("accept-{}.log", c.name));
            let said = |why: &str| format!("- {}{why}\n{}", c.what, tail(&log, ACCEPT_TAIL));
            match c.run(at, &environ::added(&self.project), &self.env(into), &log, into.is_some())? {
                Answer::Works => {}
                Answer::Missing => missing.push(said("")),
                // Тоже к человеку: верить такой проверке нельзя, а чинить её агенту не дают.
                Answer::Broken(_) if c.changed() => broken.push(crate::words::accept_changed(&c.name)),
                Answer::Broken(code) => broken.push(said(&format!(" ({}: {})", c.name, verdict(code)))),
            }
        }
        let passed = checks.len() - missing.len() - broken.len();
        out.say(&format!("приёмка: прошло {passed} из {}, {} с", checks.len(), since.elapsed().as_secs()));
        if !broken.is_empty() {
            return Err(Flaw::AcceptBroken { what: broken.join("\n") });
        }
        if missing.is_empty() { Ok(()) } else { Err(Flaw::Accept { what: missing.join("\n") }) }
    }

    /// Файлы влитой работы, самые изменённые первыми.
    pub fn touched(&self) -> PathBuf {
        self.logs.join("touched")
    }

    fn past(&self) -> PathBuf {
        self.logs.join(PAST)
    }

    fn shown(&self) -> PathBuf {
        self.logs.join(SHOWN)
    }

    /// Урезанные тесты и изменённые настройки, на которые человек ещё не согласился.
    fn unagreed(&self, work: &Work, tips: &Tips) -> Result<Vec<String>> {
        // Строка о настройках не меняется от правки к правке, поэтому рядом записано, какое
        // содержимое показано человеку, которое по счёту согласие на строку к нему относится и
        // получено ли оно. Не прочиталось — спросить заново.
        let mut shown: BTreeMap<String, (String, usize, bool)> =
            fs::read(self.shown()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut known = self.agreed.clone();
        let mut left = Vec::new();
        for Cut { line, settings } in work.cut_tests(tips)? {
            if let Some(path) = settings {
                let now = work.entry(&tips.task, &path)?;
                let said = self.agreed.iter().filter(|a| **a == line).count();
                let seen = shown.entry(line.clone()).or_insert_with(|| (now.clone(), said + 1, false));
                if seen.0 != now {
                    *seen = (now, said + 1, false);
                }
                // Перед новой сессией очередь забывает согласия: прежний номер уже не набрать, а
                // одобренное содержимое остаётся одобренным.
                seen.1 = seen.1.min(said + 1);
                seen.2 |= said >= seen.1;
                if !seen.2 {
                    left.push(line);
                }
            // Согласие — на эти тесты, а не на любые следующие.
            } else if let Some(i) = known.iter().position(|k| *k == line) {
                known.remove(i);
            } else {
                left.push(line);
            }
        }
        if !shown.is_empty() {
            let body = serde_json::to_vec(&shown).context("не записать показанные настройки")?;
            fs::write(self.shown(), body).context("не записать показанные настройки")?;
        }
        Ok(left)
    }

    /// Взгляд со стороны — последним: смотреть то, что не прошло проверок, рано.
    fn look(&self, work: &Work, tips: &Tips, copy: &Path, out: &dyn Outside) -> Result<(), Flaw> {
        let mut past = self.seen();
        // После второго взгляда исправленное вливается без третьего: так решено.
        if past.rounds >= review::ROUNDS || self.agreed.iter().any(|a| a == review::UNSEEN) {
            return Ok(());
        }
        // Метки взгляда не просят — решают пути. Начатый взгляд доводится и без них: исправление
        // могло убрать тот самый файл.
        let risky = if self.review { None } else { work.risky(tips)? };
        if !self.review && risky.is_none() && past.rounds == 0 {
            return Ok(());
        }
        let diff = work.diff(tips, past.commit.as_deref())?;
        // Чисто было то, что смотрели: правки после этого смотрят тоже.
        if diff.is_empty() && (past.clean || past.rounds == 0) {
            return Ok(());
        }
        if let Some(path) = risky {
            out.say(&crate::words::risky_path(&path));
        }
        out.say(&format!("взгляд со стороны, {} из {}", past.rounds + 1, review::ROUNDS));
        let since = Instant::now();
        let Seen { findings, cost } = out.review(&Look { copy, diff, past: &past })?;
        past.rounds += 1;
        let (ours, others): (Vec<_>, Vec<_>) = findings.iter().cloned().partition(|f| f.ours);
        past.clean = ours.is_empty();
        past.commit = Some(tips.task.clone());
        past.findings = findings;
        self.remember(&past)?;
        let secs = since.elapsed().as_secs();
        out.say(&format!("взгляд со стороны: дефектов {}, ${cost:.2}, {secs} с", ours.len()));
        for f in &others {
            match out.found(f) {
                Ok(id) => out.say(&format!("был и до этой работы, отложен в {id}: {}", f.text())),
                Err(e) => out.say(&format!("был и до этой работы, но задача о нём не создана ({e:#}): {}", f.text())),
            }
        }
        if ours.is_empty() { Ok(()) } else { Err(Flaw::Review { findings: ours.iter().map(Finding::text).collect() }) }
    }

    /// Что правили после последнего взгляда, видел только автор: человеку сказано, куда смотреть.
    fn unseen(&self, work: &Work, tips: &Tips, out: &dyn Outside) {
        let past = self.seen();
        let Some(commit) = past.commit.filter(|_| past.rounds >= review::ROUNDS) else { return };
        match work.touched(tips, &commit) {
            Ok(files) if files.is_empty() && !past.clean => {
                let ours = past.findings.iter().filter(|f| f.ours).count();
                out.say(&format!("влито без правок после последнего взгляда, а он нашёл дефектов: {ours}"));
            }
            Ok(files) if files.is_empty() => {}
            Ok(files) => {
                out.say(&format!("после последнего взгляда исправлено, со стороны не смотрели: {}", files.join(", ")));
            }
            Err(e) => out.say(&format!("не узнать, что исправлено после последнего взгляда: {e:#}")),
        }
    }

    /// Не прочиталось — как будто не смотрели.
    fn seen(&self) -> Past {
        fs::read(self.past()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn remember(&self, past: &Past) -> Result<()> {
        let body = serde_json::to_vec(past)?;
        fs::write(self.past(), body).context("не записать, что нашёл взгляд со стороны")
    }

    /// Имена переменных — от bdv: их знают уже написанные проверки.
    fn env(&self, into: Option<&str>) -> Vec<(String, String)> {
        let into = into.map(|b| ("BDV_INTO".to_owned(), b.to_owned()));
        into.into_iter().chain([("BDV_TASK".to_owned(), rules::task_branch(&self.issue))]).collect()
    }
}

fn verdict(code: Option<i32>) -> String {
    match code {
        Some(0) => "прошла".into(),
        Some(code) => format!("не прошла, код {code}"),
        None => "не уложилась в срок".into(),
    }
}

/// Последние строки вывода.
fn tail(log: &Path, most: usize) -> String {
    let all = fs::read(log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<&str> = all.trim_end().lines().collect();
    let end = lines[lines.len().saturating_sub(most)..].join("\n");
    // Одна строка бывает в мегабайт — дамп или минифицированный файл: от неё — только конец.
    match end.char_indices().nth_back(TAIL_CHARS) {
        Some((at, _)) => format!("…{}", &end[at..]),
        None => end,
    }
}

/// Больше скольких знаков хвост вывода в задачу не идёт.
const TAIL_CHARS: usize = 4_000;
