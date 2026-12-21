//! Конец эпика: каждая задача прошла свои проверки, а целое ещё никто не запускал. Полный прогон
//! идёт на вершине общей ветки в отдельной папке, чтобы не мешать человеку.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::environ;
use crate::finish::{self, Outside, Proof};
use crate::proc::{self, Cmd};
use crate::work::Work;

/// Полный прогон проекта: его пишет человек.
pub const SCRIPT: &str = ".bdv/final";

/// Полный набор ai-getaway без браузера шёл 33 минуты [213.1.8, 20.12.2026].
const TIME: Duration = Duration::from_secs(2 * 60 * 60);

/// Сколько раз начинать заново, если общую ветку сдвинули, пока шёл прогон.
const RACES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whole {
    Passed,
    Failed {
        code: i32,
    },
    /// Не уложился в срок.
    Late,
}

/// Эпик, все задачи которого влиты.
#[derive(Debug, Clone)]
pub struct Ending {
    pub work: Work,
    pub epic: String,
    /// Куда писать полный вывод.
    pub log: PathBuf,
    /// Очередь забывают: прогон убирает за собой и кончается.
    pub stop: Arc<AtomicBool>,
}

impl Ending {
    pub fn run(&self, out: &dyn Outside) -> Result<Whole> {
        // Прогон, брошенный убитой очередью, ещё идёт в папке, которую lay сейчас уберёт.
        let script = self.log.with_extension("sh");
        if proc::end_orphan(&self.log, &script.display().to_string())? {
            out.say("остановлен полный прогон, оставшийся от прежней очереди");
        }
        for _ in 0..RACES {
            let tip = self.work.tip()?;
            let proof = Proof { tree: self.work.tree(&tip)?, script: self.work.read(&tip, SCRIPT)? };
            // Свежая копия коммита ничем от него не отличается, поэтому папку не раскладываем.
            let whole = if let Some(done) = out.proven(&proof) {
                out.say(&finish::again("полный прогон", &done));
                Whole::Passed
            } else {
                let at = self.work.lay(&self.epic, &tip)?;
                let whole = self.check(&proof, &at, out);
                if let Err(e) = out.undock(&at).and_then(|_| self.work.lift(&at)) {
                    out.say(&format!("папка полного прогона осталась: {e:#}"));
                }
                whole?
            };
            // Иначе ответ был бы о прежнем коде.
            if self.work.tip()? == tip {
                return Ok(whole);
            }
        }
        bail!("ветку {} всё время кто-то двигает", self.work.into)
    }

    fn check(&self, proof: &Proof, at: &Path, out: &dyn Outside) -> Result<Whole> {
        if let Some(dir) = self.log.parent() {
            fs::create_dir_all(dir).with_context(|| format!("не создать {}", dir.display()))?;
        }
        // Из самого коммита и вне папки прогона: там файл могли бы подменить.
        let script = self.log.with_extension("sh");
        fs::write(&script, &proof.script).context("не записать полный прогон")?;
        out.say("все задачи влиты: запускаю полный прогон");
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![script.display().to_string()],
            only: Some(environ::added(&self.work.project)),
            env: Vec::new(),
            dir: at.to_owned(),
            timeout: TIME,
        };
        let since = Instant::now();
        let code = proc::stoppable(&cmd, &self.log, &self.stop)?;
        let verdict = match code {
            Some(0) => "прошёл".into(),
            Some(code) => format!("не прошёл, код {code}"),
            None => "не уложился в срок".into(),
        };
        out.say(&format!("полный прогон {verdict}, {} мин", since.elapsed().as_secs().div_ceil(60)));
        out.prove(proof, code == Some(0));
        Ok(match code {
            Some(0) => Whole::Passed,
            Some(code) => Whole::Failed { code },
            None => Whole::Late,
        })
    }
}
