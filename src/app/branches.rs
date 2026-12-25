//! Порядок веток и выпуск версии: `bdvr flow` и `bdvr release`.

use std::cell::RefCell;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail, ensure};
use bdvr::accept::Prints;
use bdvr::board::{Board, Flaky};
use bdvr::config::{self, Stamp};
use bdvr::ending::Ending;
use bdvr::finish::{self, Flaw, Outside, Proof};
use bdvr::flow::{Flow, Push, Template};
use bdvr::release::{self, Released};
use bdvr::review::{Blind, Finding, Look, Seen};
use bdvr::settings::{self, Checks, Session};
use bdvr::work::{self, Range, Work};
use bdvr::{digest, dock, remote, words};
use jiff::Timestamp;

use crate::app::{GIT, plain, told};

/// Запись доски: какие изменения в хуках и настройках git назвал прошлый `release`. Согласие — на них и ни на какие
/// другие.
const SHOWN: &str = "release git";

/// `bdvr flow`: показать порядок веток или записать готовый в файл проекта.
pub(crate) fn flow(home: &Path, project: &Path, name: Option<&str>, push: bool, main: Option<String>) -> Result<()> {
    let read = || {
        let (files, skipped) = config::layers(home, project);
        skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
        Flow::of(&files)
    };
    let work = Work::at(project);
    let there =
        |branch: &str| work.has(branch).unwrap_or(false) || remote::offers(&work, branch).is_ok_and(|b| b.is_some());
    let Some(name) = name else {
        let flow = read();
        println!("{}", words::flow(&flow, there(flow.main())));
        return Ok(());
    };
    let template = Template::find(name).with_context(|| words::no_flow(name))?;
    // Уже выбранная ветка выпусков — и есть главная, как бы она ни называлась.
    let main = match main.or_else(|| read().release) {
        Some(main) => main,
        None => ["master", "main"].into_iter().find(|b| there(b)).context(words::NO_MAIN)?.to_owned(),
    };
    ensure!(there(&main), "нет ветки {main}");
    let base = template.base(&main);
    // Ветку, которая на сервере уже есть, заводят от неё: от главной она разошлась бы с той с первого коммита.
    for branch in [main.as_str(), base] {
        if let Some(from) = remote::adopt(&work, branch)? {
            println!("{}", words::branch_made(branch, &from));
        }
    }
    if !work.has(base)? {
        work.begin(base, &work.commit(&main)?)?;
        println!("{}", words::branch_made(base, &main));
    }
    let path = config::project(project)?;
    for (key, value) in template.keys(&main, push) {
        let entry = settings::find(key).map_err(|why| anyhow!(why))?;
        println!("{}", words::flow_key(key, value.as_ref()));
        config::save(&path, entry, value, false)?;
    }
    println!("{}", words::flow_saved(&path.display().to_string()));
    let flow = read();
    if flow.land != template.land {
        println!("{}", words::flow_stricter(flow.land.word()));
    }
    if let Some(open) = work.open()?.filter(|open| open != base) {
        println!("{}", words::flow_elsewhere(&open, base));
    }
    Ok(())
}

/// `bdvr release`: рабочая ветка — в ветку выпусков, с тегом. Без номера — что в неё войдёт.
pub(crate) fn release(
    root: &Path,
    home: &Path,
    project: &Path,
    version: Option<&str>,
    fix: bool,
    agree: bool,
) -> Result<ExitCode> {
    let (files, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let flow = Flow::of(&files);
    let to = flow.release.clone().context(words::NO_RELEASES)?;
    let from = flow.main().to_owned();
    let board = Board::open(root, project)?;
    let build = Session::of(&files).build;
    let work = Work { project: project.to_owned(), into: from.clone(), base: Some(to.clone()), agreed: None, build };
    for branch in [&from, &to] {
        if let Some(there) = remote::adopt(&work, branch)? {
            println!("{}", words::branch_made(branch, &there));
        }
    }
    let done = |before: Option<&str>, now: &str| {
        let held = |old: &str, new: &str| work.holds(old, new).unwrap_or(false);
        let fresh = |commit: &str| held(commit, now) && !before.is_some_and(|before| held(commit, before));
        digest::landed_titles(&board, &fresh).unwrap_or_default()
    };
    let Some(version) = version else {
        let pending = release::pending(&work, &from, &to)?;
        println!("{}", words::release_pending(&pending, &from, &to, &done(Some(&pending.range.0), &pending.range.1)));
        return Ok(ExitCode::SUCCESS);
    };
    // Свой замок, а не замок очереди: выпускать можно и пока она идёт, но не дважды сразу.
    let _lock = board.claim("release.lock")?.context(words::RELEASE_GOES)?;
    // Проверка выполнит код проекта, а отправка пойдёт по адресу из настроек git: сверить их надо раньше.
    let now = work::git_prints(project)?;
    let shown = board.note::<String>(SHOWN)?.filter(|_| agree);
    if let Some(sealed) = board.note::<Prints>(GIT)?
        && let Err(flaw) = finish::compare_git(None, &sealed, &now, &|mark| shown.as_deref() == Some(mark), &[])
    {
        if let Flaw::GitChanged { mark, .. } = &flaw {
            board.put(SHOWN, mark)?;
        }
        println!("{}", plain(&words::release_git(&words::flaw(&flaw), version)));
        return Ok(ExitCode::FAILURE);
    }
    board.put(GIT, &now)?;
    let agreed = Work { agreed: Some(Arc::new(now)), ..work.clone() };
    let minutes = Checks::of(&files).final_minutes;
    let bare = Ending::bare("release".into(), agreed, flow.clone(), minutes, board.checks("release"));
    let checked = |commit: &str| board.is_fit(commit).unwrap_or(false);
    let console = Console { project, board: &board, passed: RefCell::default(), held: RefCell::default() };
    match release::run(&bare, (&from, &to), version, fix, &checked, &done, &console)? {
        Released::Done { tag, commit } => {
            let said = words::released(&tag, &to, &commit);
            println!("{said}");
            if flow.push == Push::None {
                println!("{}", words::release_only_here(&to, &tag));
            }
            board.tell(Timestamp::now(), None, &said)?;
            Ok(ExitCode::SUCCESS)
        }
        Released::Not(why) => {
            let again = format!("bdvr release {version}{}", if fix { " --fix" } else { "" });
            println!("{}", plain(&words::not_released(&why, &again)));
            Ok(ExitCode::FAILURE)
        }
    }
}

/// Проверка, которую ведёт сам человек в терминале: ни задач, ни ревью у неё нет.
struct Console<'a> {
    project: &'a Path,
    board: &'a Board,
    /// Что прошло в этом выпуске: оба его шага часто кончаются одним и тем же кодом.
    passed: RefCell<Vec<Proof>>,
    /// Что уже сказано о неотправленном: ветку выпусков отправляют оба шага, и человек прочёл бы одно и то же дважды.
    held: RefCell<Vec<String>>,
}

impl Outside for Console<'_> {
    fn say(&self, text: &str) {
        if words::held_branch(text).is_some() {
            let mut held = self.held.borrow_mut();
            if held.iter().any(|said| said == text) {
                return;
            }
            held.push(text.to_owned());
        }
        told(self.board, text);
    }
    fn undock(&self, copy: &Path) -> Result<Vec<String>> {
        dock::clean(copy, self.project)
    }
    fn close(&self, issue: &str) -> Result<()> {
        bail!("{issue}: у выпуска задач нет")
    }
    fn review(&self, _: &Look) -> Result<Seen, Blind> {
        Err(Blind::Lost("у выпуска ревью нет".into()))
    }
    fn found(&self, _: &Finding) -> Result<String> {
        bail!("у выпуска ревью нет")
    }
    fn proven(&self, proof: &Proof) -> Option<String> {
        self.passed.borrow().contains(proof).then(|| words::THIS_RELEASE.to_owned())
    }
    fn prove(&self, proof: &Proof, passed: bool) {
        if passed {
            self.passed.borrow_mut().push(proof.clone());
        }
    }
    fn fit(&self, commit: &str) {
        if let Err(e) = self.board.fit(commit) {
            self.say(&words::fit_unsaved(&format!("{e:#}")));
        }
    }
    fn flaky(&self, _: &str) {}
    fn flakes(&self) -> Vec<Flaky> {
        Vec::new()
    }
    fn reseal(&self, _: &Prints) {}
    fn reseal_git(&self, _: &Prints) {}
    fn reseal_person(&self, _: &Stamp) {}
    fn heeded_person(&self, _: &Stamp) {}
    fn forwarded(&self, _: Range) {}
    fn ranges(&self) -> Vec<Range> {
        Vec::new()
    }
}
