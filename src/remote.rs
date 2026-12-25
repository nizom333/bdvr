//! Сервер: сюда уходят готовые ветки и отсюда приходит сделанное другими. Чужого здесь не стирают: ветка на сервере
//! только продолжается, а удаляется лишь та, которую завела сама очередь, и пока в ней нет чужих коммитов.
//!
//! Что в общей ветке на сервере уже учтено, очередь помнит сама, в `refs/bdvr/`: ссылки `refs/remotes` двигает любой
//! `git fetch` человека, и увиденное по ним не отличить от взятого.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::finish::Flaw;
use crate::flow::Flow;
use crate::leak::{self, Leak};
use crate::proc::{self, Cmd, Done};
use crate::words;
use crate::work::{Range, Work, reason};

/// Память о ветке: вершина на сервере, коммиты которой уже есть здесь или отсюда и пришли.
const SEEN: &str = "seen";

/// Память о ветке: на сервере её завела сама очередь.
const MADE: &str = "made";

/// Чем кончилась отправка.
#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    /// Ветка на сервере — на этом коммите. Внутри — адрес, по которому сервер предложил открыть pull request.
    Done(Option<String>),
    /// На сервере есть коммиты, которых в отправленном нет.
    Behind,
    /// Ветку переписали здесь или на сервере: отправка вернула бы убранное или ничего не продолжила бы. Которая верна,
    /// знает только человек.
    Rewritten,
    /// Нет связи, доступа или ветка защищена: словами git или самого сервера.
    Refused(String),
    /// Не отправлялось: внутри похоже на ключ или пароль, и где. Отправить может только человек, своим `git push`:
    /// после него это на сервере уже есть, и второй раз его не спросят.
    Held(Vec<Leak>),
}

/// Что вышло с pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Открыт сейчас или раньше: его адрес.
    Open(String),
    /// Открыть его должен человек, по этому адресу; `why` — почему не вышло у очереди.
    Offered { url: String, why: String },
    /// Ни того, ни другого: почему.
    Not(String),
}

/// Что стало с pull request.
#[derive(Debug, PartialEq, Eq)]
pub enum Fate {
    /// Принят в ветку `into`: `head` — что приняли, `merge` — её коммит, с которым оно в неё вошло.
    Accepted {
        head: String,
        merge: String,
        into: String,
    },
    Waits,
    /// Закрыт непринятым.
    Closed,
    /// Спросить не вышло: например, нет программы `gh`.
    Unknown,
}

/// Общая ветка на сервере рядом со здешней.
#[derive(Debug, PartialEq, Eq)]
pub enum Beside {
    /// Здесь есть всё, что там: ту можно продолжать.
    Held,
    /// Там есть новое.
    More,
    /// Переписали здесь или там.
    Apart,
}

pub struct Remote<'a> {
    work: &'a Work,
    pub name: String,
    /// `Flow::trusting`: отправлять, не ища ключей и паролей.
    trusting: bool,
}

impl<'a> Remote<'a> {
    /// `origin`, а без него — единственный; из нескольких чужих не выбирают.
    pub fn of(work: &'a Work) -> Result<Option<Self>> {
        let all = work.git(&work.project, &["remote"])?;
        let names: Vec<&str> = all.lines().collect();
        let name = match names[..] {
            [only] => Some(only),
            _ => names.into_iter().find(|name| *name == "origin"),
        };
        Ok(name.map(|name| Self { work, name: name.to_owned(), trusting: false }))
    }

    /// С этим порядком веток: искать ли ключи и пароли, решает он.
    pub fn under(self, flow: &Flow) -> Self {
        Self { trusting: flow.trusting, ..self }
    }

    /// Вершины этих веток на сервере, уже вместе с кодом; чего там нет, того нет и в ответе.
    pub fn fetch(&self, branches: &[&str]) -> Result<BTreeMap<String, String>> {
        let there = self.heads(branches)?;
        let mut specs = Vec::new();
        for (branch, tip) in &there {
            if self.known(branch)?.as_ref() != Some(tip) {
                specs.push(format!("+refs/heads/{branch}:{}", self.tracking(branch)));
            }
        }
        self.bring(&specs)?;
        let mut tips = BTreeMap::new();
        for branch in there.into_keys() {
            // Пока шёл второй вопрос, ветку могли и сдвинуть: верно то, что пришло.
            if let Some(tip) = self.known(&branch)? {
                tips.insert(branch, tip);
            }
        }
        Ok(tips)
    }

    /// Забирает теги выпусков, которых здесь нет, и отдаёт имена всех, что есть на сервере.
    pub fn tags(&self) -> Result<BTreeSet<String>> {
        let all = self.listed(&["refs/tags/v*".to_owned()])?;
        // Имя придумал не этот компьютер, а дальше оно станет частью команды.
        let plain = |name: &str| name.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b));
        let names = all.into_keys().filter_map(|name| name.strip_prefix("refs/tags/").map(str::to_owned));
        let names: BTreeSet<String> = names.filter(|name| plain(name)).collect();
        let here = self.work.git(&self.work.project, &["for-each-ref", "--format=%(refname)", "refs/tags"])?;
        let here: BTreeSet<&str> = here.lines().filter_map(|l| l.strip_prefix("refs/tags/")).collect();
        let new = names.iter().filter(|name| !here.contains(name.as_str()));
        self.bring(&new.map(|name| format!("refs/tags/{name}:refs/tags/{name}")).collect::<Vec<_>>())?;
        Ok(names)
    }

    fn bring(&self, specs: &[String]) -> Result<()> {
        if specs.is_empty() {
            return Ok(());
        }
        let mut args = vec!["fetch", "-q", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules"];
        args.extend(["--", &self.name]);
        args.extend(specs.iter().map(String::as_str));
        let done = self.work.far(&args)?;
        ensure!(done.code == Some(0), "{}", why(&done));
        Ok(())
    }

    /// Продолжает ветку на сервере до этого коммита. Переписать её не может: чужие коммиты остаются.
    pub fn push(&self, commit: &str, branch: &str) -> Result<Sent> {
        self.extend(commit, branch).map(|(sent, _)| sent)
    }

    /// То же для общей ветки задач, с памятью о ней: чужое потом узнают, а своё уберут.
    pub fn share(&self, commit: &str, branch: &str) -> Result<Sent> {
        // Отставшую ветку сервер продолжит молча, а отстать она могла и потому, что коммиты из неё убрали.
        let there = match self.heads(&[branch]) {
            Ok(mut there) => there.remove(branch),
            Err(e) => return Ok(Sent::Refused(format!("{e:#}"))),
        };
        match there {
            None => self.forget(branch)?,
            Some(tip) if tip == commit => return self.count(branch, commit).map(|()| Sent::Done(None)),
            Some(tip) => match self.beside(branch, &tip, commit)? {
                Beside::Held => {}
                Beside::More => return Ok(Sent::Behind),
                Beside::Apart => return Ok(Sent::Rewritten),
            },
        }
        let (sent, new) = self.extend(commit, branch)?;
        if new {
            self.set(&self.own(MADE, branch), commit)?;
        }
        if matches!(sent, Sent::Done(_)) {
            self.count(branch, commit)?;
        }
        Ok(sent)
    }

    /// Что в ветке на сервере по сравнению с `here`. Росла ли она или её переписали, видно по вершине, учтённой в прошлый
    /// раз: пока только растут, она есть с обеих сторон.
    pub fn beside(&self, branch: &str, tip: &str, here: &str) -> Result<Beside> {
        let held = self.work.holds(tip, here)?;
        let Some(seen) = self.seen(branch)? else { return Ok(if held { Beside::Held } else { Beside::More }) };
        // О коммите, которого здесь ещё нет, судить рано: его сначала забирают.
        let there = !self.work.knows(tip)? || self.work.holds(&seen, tip)?;
        Ok(match (there, self.work.holds(&seen, here)?) {
            (true, true) if !held => Beside::More,
            // Переписал здесь и сам же заменил ту, что на сервере.
            (true, true) => Beside::Held,
            (false, false) if held => Beside::Held,
            _ => Beside::Apart,
        })
    }

    /// Что из общей ветки сервер рассмотрел, приняв `head`: коммиты, известные здесь. Убранное там до приёма рассмотрено
    /// тоже, и второй раз его не предлагают; отправленное уже после — нет. `given` — что ему отдали, `there` — где ветка
    /// там теперь. Пусто — что именно приняли, отсюда не видно.
    pub fn weighed(&self, branch: &str, given: &str, head: &str, there: Option<&String>) -> Result<Vec<String>> {
        let accepted = self.work.knows(head)?.then(|| head.to_owned());
        // Память о ветке стирают вместе с ней.
        let sent = self.seen(branch)?.unwrap_or_else(|| given.to_owned());
        if accepted.is_some() && self.work.holds(&sent, head)? {
            return Ok(accepted.into_iter().collect());
        }
        // Отправленное на месте, а в принятом его нет: оно пришло туда после приёма.
        let later = there.map_or(Ok(false), |tip| self.work.holds(&sent, tip))?;
        // Ветки там нет, а принято её начало: убрали конец или не успели принять, не узнать. Лишний раз покажут — не
        // потеряется.
        let unclear = there.is_none() && self.work.holds(head, &sent)?;
        let sent = (!later && !unclear).then_some(sent);
        Ok(sent.into_iter().chain(accepted).collect())
    }

    /// Почему `what` отправлять нельзя; `None` — можно. Не вышло посмотреть — тоже нельзя: уйдёт в другой раз, а ушедшее
    /// назад не забрать.
    fn barred(&self, what: &str, branch: Option<&str>) -> Result<Option<Sent>> {
        if self.trusting {
            return Ok(None);
        }
        let mut all: Vec<Leak> = Vec::new();
        for to in self.targets()? {
            // Что там уже есть, говорит только сервер: `refs/remotes` мог подвинуть и агент, и новое показалось бы
            // отправленным.
            let there = match self.listed_at(&to, &["refs/heads/*".to_owned(), "refs/tags/*".to_owned()]) {
                Ok(there) => there,
                Err(e) => return Ok(Some(Sent::Refused(format!("{e:#}")))),
            };
            // Чужое забирают раньше: иначе человека просили бы отправить ветку, которую сервер всё равно не примет.
            if let Some(tip) = branch.and_then(|branch| there.get(&format!("refs/heads/{branch}")))
                && !self.work.holds(tip, what)?
            {
                return Ok(Some(Sent::Behind));
            }
            match leak::unsent(self.work, what, &there.into_values().collect::<Vec<_>>()) {
                Ok(found) => all.extend(found.into_iter().filter(|leak| !all.contains(leak)).collect::<Vec<_>>()),
                Err(e) => return Ok(Some(Sent::Refused(words::not_looked(&format!("{e:#}"))))),
            }
        }
        Ok((!all.is_empty()).then_some(Sent::Held(all)))
    }

    /// Куда уйдёт отправка. Адрес для неё бывает отдельным (`pushurl`), и их бывает несколько, а по имени сервера git
    /// спрашивает тот, откуда забирают: ключ, давно лежащий на своём сервере, для открытого — новый.
    fn targets(&self) -> Result<Vec<String>> {
        let ask = |more: &[&str]| {
            self.work.git(&self.work.project, &[&["remote", "get-url"], more, &["--", &self.name]].concat())
        };
        let (from, to) = (ask(&[])?, ask(&["--push", "--all"])?);
        Ok(if from == to { vec![self.name.clone()] } else { to.lines().map(str::to_owned).collect() })
    }

    /// `true` — ветки на сервере не было, её завела эта отправка.
    fn extend(&self, commit: &str, branch: &str) -> Result<(Sent, bool)> {
        if let Some(sent) = self.barred(commit, Some(branch))? {
            return Ok((sent, false));
        }
        let unknown = self.known(branch)?.is_none();
        let why = match self.send(&format!("{commit}:refs/heads/{branch}"), None) {
            Ok(done) => {
                self.set(&self.tracking(branch), commit)?;
                let offered = done.err.lines().filter(|l| l.starts_with("remote:")).find_map(link);
                return Ok((Sent::Done(offered), done.out.lines().any(|l| l.starts_with('*'))));
            }
            Err(Sent::Refused(why)) => why,
            Err(sent) => return Ok((sent, false)),
        };
        // Связь могла оборваться и после того, как сервер всё принял: верно то, что там есть.
        let there = self.heads(&[branch]).unwrap_or_default().remove(branch);
        Ok(match there {
            Some(tip) if tip == commit => {
                self.set(&self.tracking(branch), commit)?;
                (Sent::Done(None), unknown)
            }
            Some(tip) if !self.work.holds(&tip, commit)? => (Sent::Behind, false),
            _ => (Sent::Refused(why), false),
        })
    }

    pub fn push_tag(&self, tag: &str) -> Result<Sent> {
        let name = format!("refs/tags/{tag}");
        // В его тексте — названия задач.
        if let Some(sent) = self.barred(&name, None)? {
            return Ok(sent);
        }
        let Err(sent) = self.send(&name, None) else { return Ok(Sent::Done(None)) };
        let there = self.listed(std::slice::from_ref(&name)).unwrap_or_default().remove(&name);
        Ok(match there {
            Some(there) if self.at(&name)?.as_ref() == Some(&there) => Sent::Done(None),
            Some(_) => Sent::Behind,
            None => sent,
        })
    }

    /// Удаляет ветку, пока на сервере она на этом коммите. Уже удалена — тоже хорошо.
    pub fn drop(&self, branch: &str, at: &str) -> Result<Sent> {
        let lease = format!("--force-with-lease=refs/heads/{branch}:{at}");
        let gone = || self.heads(&[branch]).is_ok_and(|there| there.is_empty());
        match self.send(&format!(":refs/heads/{branch}"), Some(&lease)) {
            Err(sent) if !gone() => Ok(sent),
            _ => self.forget(branch).map(|()| Sent::Done(None)),
        }
    }

    /// Есть ли ветка на сервере сейчас.
    pub fn has(&self, branch: &str) -> Result<bool> {
        Ok(!self.heads(&[branch])?.is_empty())
    }

    /// Где ветка на сервере была в последний раз; `None` — о ней здесь не знают.
    pub fn known(&self, branch: &str) -> Result<Option<String>> {
        self.at(&self.tracking(branch))
    }

    /// Вершина ветки на сервере, уже учтённая здесь; `None` — очередь эту ветку ещё не отправляла и не брала.
    pub fn seen(&self, branch: &str) -> Result<Option<String>> {
        self.at(&self.own(SEEN, branch))
    }

    /// Учитывает вершину ветки на сервере: её коммиты теперь есть и здесь.
    pub fn count(&self, branch: &str, tip: &str) -> Result<()> {
        self.set(&self.own(SEEN, branch), tip)
    }

    /// Завела ли ветку на сервере очередь.
    pub fn made(&self, branch: &str) -> Result<bool> {
        Ok(self.at(&self.own(MADE, branch))?.is_some())
    }

    /// Забывает ветку: её на сервере больше нет.
    pub fn forget(&self, branch: &str) -> Result<()> {
        for name in [self.tracking(branch), self.own(SEEN, branch), self.own(MADE, branch)] {
            self.work.git(&self.work.project, &["update-ref", "-d", &name])?;
        }
        Ok(())
    }

    pub fn fate(&self, url: &str) -> Fate {
        let said = self.gh(&["pr", "view", url, "--json", "state,headRefOid,mergeCommit,baseRefName"]);
        said.ok().filter(|done| done.code == Some(0)).map_or(Fate::Unknown, |done| fate(&done.out))
    }

    /// Программа GitHub, вошедшая под именем человека; спросить что-нибудь ей тоже не у кого.
    fn gh(&self, args: &[&str]) -> Result<Done> {
        proc::output(&Cmd {
            program: "gh".into(),
            args: args.iter().map(ToString::to_string).collect(),
            only: None,
            env: vec![("GH_PROMPT_DISABLED".into(), Some("1".into()))],
            dir: self.work.project.clone(),
            timeout: Duration::from_secs(120),
        })
    }

    /// Открывает pull request; `offered` — адрес, который сервер назвал, принимая ветку.
    pub fn request(
        &self,
        base: &str,
        branch: &str,
        title: &str,
        text: &str,
        offered: Option<String>,
    ) -> Result<Request> {
        let address = self.work.git(&self.work.project, &["remote", "get-url", "--push", &self.name])?;
        let mut left = words::NO_GH.to_owned();
        // Названия задач пишут люди, и в ветке их нет: её проверка о них ничего не говорит.
        if !self.trusting && !leak::find("", &format!("{title}\n{text}")).is_empty() {
            words::REQUEST_LOOKS_SECRET.clone_into(&mut left);
        } else if address.contains("github") {
            let mut args = vec!["pr", "create", "--base", base, "--head", branch, "--title", title, "--body", text];
            let repo = slug(address.trim());
            args.extend(repo.iter().flat_map(|repo| ["--repo", repo]));
            left = match self.gh(&args) {
                // Открытый раньше она называет в отказе.
                Ok(done) => match link(&format!("{}\n{}", done.out, done.err)).filter(|url| url.contains("/pull/")) {
                    Some(url) => return Ok(Request::Open(url)),
                    None => why(&done),
                },
                Err(e) => format!("{e:#}"),
            };
        }
        Ok(match offered {
            Some(url) => Request::Offered { url, why: left },
            None => Request::Not(left),
        })
    }

    fn tracking(&self, branch: &str) -> String {
        format!("refs/remotes/{}/{branch}", self.name)
    }

    /// Ссылка памяти: `git branch` её не показывает, а `git push` не отправляет.
    fn own(&self, what: &str, branch: &str) -> String {
        format!("refs/bdvr/{what}/{}/{branch}", self.name)
    }

    fn at(&self, name: &str) -> Result<Option<String>> {
        let done = self.work.raw(&self.work.project, &["rev-parse", "-q", "--verify", name])?;
        Ok((done.code == Some(0)).then(|| done.out.trim().to_owned()))
    }

    fn set(&self, name: &str, commit: &str) -> Result<()> {
        self.work.git(&self.work.project, &["update-ref", name, commit]).map(drop)
    }

    /// Только имена и вершины, без кода.
    fn heads(&self, branches: &[&str]) -> Result<BTreeMap<String, String>> {
        let names: Vec<String> = branches.iter().map(|b| format!("refs/heads/{b}")).collect();
        let mut all = self.listed(&names)?;
        // Имя git сравнивает с конца: `x/refs/heads/a` ему тоже `refs/heads/a`.
        let ours = names.iter().filter_map(|name| all.remove_entry(name));
        Ok(ours.map(|(name, tip)| (name["refs/heads/".len()..].to_owned(), tip)).collect())
    }

    /// Что на сервере подходит под эти имена, как есть.
    fn listed(&self, names: &[String]) -> Result<BTreeMap<String, String>> {
        self.listed_at(&self.name, names)
    }

    /// То же по адресу или имени сервера `at`.
    fn listed_at(&self, at: &str, names: &[String]) -> Result<BTreeMap<String, String>> {
        let mut args = vec!["ls-remote", "--refs", "--", at];
        args.extend(names.iter().map(String::as_str));
        let done = self.work.far(&args)?;
        ensure!(done.code == Some(0), "{}", why(&done));
        let all = done.out.lines().filter_map(|line| line.split_once('\t'));
        Ok(all.map(|(tip, name)| (name.to_owned(), tip.to_owned())).collect())
    }

    /// Ошибка — чем кончилось, если не принято.
    fn send(&self, spec: &str, lease: Option<&str>) -> Result<Done, Sent> {
        let mut args = vec!["push", "--porcelain", "--no-follow-tags", "--recurse-submodules=no"];
        args.extend(lease);
        args.extend(["--", &self.name, spec]);
        let done = self.work.far(&args).map_err(|e| Sent::Refused(format!("{e:#}")))?;
        if done.code == Some(0) {
            return Ok(done);
        }
        let behind = ["(fetch first)", "(non-fast-forward)", "(stale info)"];
        let refused = done.out.lines().find(|l| l.starts_with('!'));
        Err(match refused {
            Some(line) if behind.iter().any(|mark| line.contains(mark)) => Sent::Behind,
            _ => Sent::Refused(why(&done)),
        })
    }
}

/// Отправляет основную ветку или ветку выпусков и говорит, что вышло. `Behind` — на сервере в ней есть чужое, и его
/// нужно сначала забрать. Любой другой отказ слиянию не мешает: здесь работа уже есть и уйдёт со следующей отправкой.
pub fn deliver(work: &Work, flow: &Flow, commit: &str, branch: &str, say: &dyn Fn(&str)) -> Result<Sent> {
    let Some(remote) = Remote::of(work)?.map(|remote| remote.under(flow)) else {
        say(words::NO_SERVER);
        return Ok(Sent::Refused(words::NO_SERVER.to_owned()));
    };
    if let Some(on) = remote.known(branch)?
        && work.holds(commit, &on)?
    {
        return Ok(Sent::Done(None));
    }
    let sent = remote.push(commit, branch)?;
    match &sent {
        Sent::Done(_) => say(&words::sent(branch, &remote.name)),
        Sent::Refused(why) => say(&words::not_sent(branch, &remote.name, why)),
        Sent::Held(found) => say(&words::held(branch, &remote.name, found)),
        Sent::Behind | Sent::Rewritten => {}
    }
    Ok(sent)
}

/// Отправляет общую ветку посреди работы и говорит, что вышло. Чужое в ней заберёт конец спецификации: там слитое и
/// проверят.
pub fn share(work: &Work, flow: &Flow, say: &dyn Fn(&str)) -> Result<Sent> {
    let Some(remote) = Remote::of(work)?.map(|remote| remote.under(flow)) else {
        say(words::NO_SERVER);
        return Ok(Sent::Refused(words::NO_SERVER.to_owned()));
    };
    let (branch, server) = (work.into.as_str(), remote.name.as_str());
    let sent = remote.share(&work.tip()?, branch)?;
    say(&match &sent {
        Sent::Done(_) => words::sent(branch, server),
        // Ветку, которую никуда не вливают, заканчивает человек: слитое с чужим там никто не проверил бы.
        Sent::Behind if work.base.is_none() => words::behind(branch),
        Sent::Behind => words::strangers(branch),
        Sent::Rewritten => words::rewritten_here(branch, server),
        Sent::Refused(why) => words::not_sent(branch, server, why),
        Sent::Held(found) => words::held(branch, server, found),
    });
    Ok(sent)
}

/// Ждёт ли ещё эта ветка отправки: человек мог отправить её сам или убрать. К серверу не ходит: вершину там после
/// отправки помнит git.
pub fn waits(work: &Work, server: &str, branch: &str) -> Result<bool> {
    let remote = Remote { work, name: server.to_owned(), trusting: false };
    let Some(here) = remote.at(&format!("refs/heads/{branch}"))? else { return Ok(false) };
    Ok(!remote.known(branch)?.is_some_and(|there| work.holds(&here, &there).unwrap_or(false)))
}

/// Подтягивает ветку к тому, что в ней на сервере: имя сервера и что пришло. `None` — нового нет или здесь есть своё, и
/// разбираться будет конец спецификации.
pub fn refresh(work: &Work, branch: &str) -> Result<Option<(String, Range)>> {
    let Some(remote) = Remote::of(work)? else { return Ok(None) };
    let there = remote.fetch(&[branch])?;
    let Some(tip) = there.get(branch) else { return Ok(None) };
    match work.refresh(branch, tip, &|| Ok(())) {
        Ok(range) => Ok(range.map(|range| (remote.name, range))),
        Err(Flaw::UserFiles) => bail!(words::base_busy(branch)),
        Err(flaw) => bail!(words::flaw(&flaw)),
    }
}

/// Ветка, которой здесь нет, а на сервере есть, как в свежей копии репозитория: откуда её взять и вершина. К серверу не
/// ходит: он всё сказал, когда проект скопировали.
pub fn offers(work: &Work, branch: &str) -> Result<Option<(String, String)>> {
    let Some(remote) = Remote::of(work)?.filter(|_| !work.has(branch).unwrap_or(true)) else { return Ok(None) };
    Ok(remote.known(branch)?.map(|tip| (format!("{}/{branch}", remote.name), tip)))
}

/// Заводит здесь такую ветку; отдаёт, откуда она взята. `None` — ветка уже есть или взять её неоткуда.
pub fn adopt(work: &Work, branch: &str) -> Result<Option<String>> {
    let Some((from, tip)) = offers(work, branch)? else { return Ok(None) };
    work.begin(branch, &tip)?;
    Ok(Some(from))
}

/// Что `gh` ответила о pull request.
fn fate(said: &str) -> Fate {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Said {
        state: String,
        head_ref_oid: String,
        merge_commit: Option<Merge>,
        base_ref_name: String,
    }
    #[derive(Deserialize)]
    struct Merge {
        oid: String,
    }
    let commit = |text: &str| text.len() >= 40 && text.bytes().all(|b| b.is_ascii_hexdigit());
    let Ok(said) = serde_json::from_str::<Said>(said) else { return Fate::Unknown };
    match (said.state.as_str(), said.merge_commit) {
        ("MERGED", Some(merge)) if commit(&merge.oid) && commit(&said.head_ref_oid) => {
            Fate::Accepted { head: said.head_ref_oid, merge: merge.oid, into: said.base_ref_name }
        }
        ("OPEN", _) => Fate::Waits,
        ("CLOSED", _) => Fate::Closed,
        _ => Fate::Unknown,
    }
}

/// Владелец и имя репозитория на github.com: когда удалённых репозиториев несколько, `gh` сама не выбирает.
fn slug(address: &str) -> Option<String> {
    let (before, path) = address.split_once("github.com")?;
    let path = path.strip_prefix([':', '/']).filter(|_| before.is_empty() || before.ends_with(['@', '/']))?;
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then(|| path.to_owned())
}

/// Почему не вышло: сначала слова самого сервера, потом причина отказа, потом слова git.
fn why(done: &Done) -> String {
    let server = done.err.lines().filter_map(|l| l.strip_prefix("remote:")).map(str::trim);
    let server = server.into_iter().find_map(|l| l.strip_prefix("error:").or_else(|| l.strip_prefix("fatal:")));
    let refused = done.out.lines().find(|l| l.starts_with('!')).and_then(|l| l.rsplit_once('(')?.1.strip_suffix(')'));
    hidden(server.or(refused).map_or_else(|| reason(done), str::to_owned).trim())
}

/// Без имени и пароля в адресе: строка идёт в журнал и на экран.
fn hidden(text: &str) -> String {
    let mut parts = text.split("://");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let host = part.find(['/', ' ', '\'', '"']).unwrap_or(part.len());
        let from = part[..host].rfind('@').map_or(0, |at| at + 1);
        out += "://";
        out += &part[from..];
    }
    out
}

/// Первый адрес в тексте.
fn link(text: &str) -> Option<String> {
    let from = text.find("https://")?;
    text[from..].split_whitespace().next().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(out: &str, err: &str) -> Done {
        Done { code: Some(1), out: out.into(), err: err.into() }
    }

    #[test]
    fn a_refusal_is_told_in_the_words_of_the_server() {
        let out = "To https://github.com/x/y.git\n!\tabc:refs/heads/develop\t[remote rejected] (protected branch hook declined)\nDone\n";
        let err = "remote: error: GH006: Protected branch update failed for refs/heads/develop.        \nremote: \n\
            error: failed to push some refs to 'https://github.com/x/y.git'\n";
        assert_eq!(why(&done(out, err)), "GH006: Protected branch update failed for refs/heads/develop.");
        assert_eq!(why(&done(out, "")), "protected branch hook declined");
        let err = "fatal: unable to access 'https://github.com/x/y.git/': Could not resolve host: github.com\n";
        assert_eq!(why(&done("", err)), err.trim());
    }

    #[test]
    fn a_password_in_the_address_is_not_told() {
        let text = "fatal: unable to access 'https://me:secret@github.com/x/y.git/': 403, see https://h.io/a@b";
        assert_eq!(hidden(text), "fatal: unable to access 'https://github.com/x/y.git/': 403, see https://h.io/a@b");
        assert_eq!(hidden("ssh://git@h.io/x нет"), "ssh://h.io/x нет");
        assert_eq!(hidden("без адреса"), "без адреса");
    }

    #[test]
    fn the_link_of_a_request_is_found_in_the_answer_of_the_server() {
        let err = "remote: \nremote: Create a pull request for 'rel' on GitHub by visiting:        \n\
            remote:      https://github.com/x/y/pull/new/rel        \nremote: \n";
        assert_eq!(err.lines().find_map(link).as_deref(), Some("https://github.com/x/y/pull/new/rel"));
        assert_eq!(link("remote: Resolving deltas: 100%"), None);
    }

    #[test]
    fn the_answer_about_a_request_is_read_only_whole() {
        let (head, merge) = ("a".repeat(40), "b".repeat(40));
        let said = |state: &str, merge: &str| {
            format!(r#"{{"baseRefName":"develop","headRefOid":"{head}","mergeCommit":{merge},"state":"{state}"}}"#)
        };
        let commit = format!(r#"{{"oid":"{merge}"}}"#);
        let accepted = Fate::Accepted { head: head.clone(), merge: merge.clone(), into: "develop".into() };
        assert_eq!(fate(&said("MERGED", &commit)), accepted);
        assert_eq!(fate(&said("OPEN", "null")), Fate::Waits);
        assert_eq!(fate(&said("CLOSED", "null")), Fate::Closed);
        for strange in [said("MERGED", "null"), said("MERGED", r#"{"oid":"--all"}"#), "MERGED".into(), String::new()] {
            assert_eq!(fate(&strange), Fate::Unknown, "{strange}");
        }
    }

    #[test]
    fn the_repository_is_named_only_for_a_plain_github_address() {
        for address in [
            "https://github.com/x/y.git",
            "https://me:secret@github.com/x/y",
            "git@github.com:x/y.git",
            "ssh://git@github.com/x/y.git/",
        ] {
            assert_eq!(slug(address).as_deref(), Some("x/y"), "{address}");
        }
        for address in [
            "https://github.example.com/x/y.git",
            "https://notgithub.com/x/y.git",
            "https://github.com.example.org/x/y",
            "ssh://git@ssh.github.com:443/x/y.git",
            "git@github-work:x/y.git",
            "https://github.com/x",
        ] {
            assert_eq!(slug(address), None, "{address}");
        }
    }
}
