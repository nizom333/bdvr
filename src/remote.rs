//! Сервер: сюда уходят готовые ветки и отсюда приходит сделанное другими. Чужого здесь не стирают: ветка на сервере
//! только продолжается, а лишняя удаляется, пока в ней ровно то, что отправила сама очередь.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Result, bail, ensure};

use crate::finish::Flaw;
use crate::proc::{self, Cmd, Done};
use crate::words;
use crate::work::{Range, Work, reason};

/// Чем кончилась отправка.
#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    /// Ветка на сервере — на этом коммите. Внутри — адрес, по которому сервер предложил открыть pull request.
    Done(Option<String>),
    /// На сервере есть коммиты, которых в отправленном нет.
    Behind,
    /// Нет связи, доступа или ветка защищена: словами git или самого сервера.
    Refused(String),
}

/// Что вышло с pull request.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// Открыт сейчас или раньше: его адрес.
    Open(String),
    /// Открыть его должен человек, по этому адресу.
    Offered(String),
    /// Ни того, ни другого: почему.
    Not(String),
}

pub struct Remote<'a> {
    work: &'a Work,
    pub name: String,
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
        Ok(name.map(|name| Self { work, name: name.to_owned() }))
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
        if !specs.is_empty() {
            let mut args = vec!["fetch", "-q", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules"];
            args.extend(["--", &self.name]);
            args.extend(specs.iter().map(String::as_str));
            let done = self.work.far(&args)?;
            ensure!(done.code == Some(0), "{}", why(&done));
        }
        let mut tips = BTreeMap::new();
        for branch in there.into_keys() {
            // Пока шёл второй вопрос, ветку могли и сдвинуть: верно то, что пришло.
            if let Some(tip) = self.known(&branch)? {
                tips.insert(branch, tip);
            }
        }
        Ok(tips)
    }

    /// Продолжает ветку на сервере до этого коммита. Переписать её не может: чужие коммиты остаются.
    pub fn push(&self, commit: &str, branch: &str) -> Sent {
        self.send(&format!("{commit}:refs/heads/{branch}"), None)
    }

    pub fn push_tag(&self, tag: &str) -> Sent {
        self.send(&format!("refs/tags/{tag}"), None)
    }

    /// Удаляет ветку, пока на сервере она там же, где её оставила очередь. Уже удалена — тоже хорошо.
    pub fn drop(&self, branch: &str) -> Result<Sent> {
        let Some(known) = self.known(branch)? else { return Ok(Sent::Done(None)) };
        if self.heads(&[branch])?.is_empty() {
            self.forget(branch)?;
            return Ok(Sent::Done(None));
        }
        let lease = format!("--force-with-lease=refs/heads/{branch}:{known}");
        Ok(self.send(&format!(":refs/heads/{branch}"), Some(&lease)))
    }

    /// Где ветка на сервере была в последний раз; `None` — о ней здесь не знают.
    pub fn known(&self, branch: &str) -> Result<Option<String>> {
        let done = self.work.raw(&self.work.project, &["rev-parse", "-q", "--verify", &self.tracking(branch)])?;
        Ok((done.code == Some(0)).then(|| done.out.trim().to_owned()))
    }

    /// Забывает, где ветка была: её на сервере больше нет.
    pub fn forget(&self, branch: &str) -> Result<()> {
        self.work.git(&self.work.project, &["update-ref", "-d", &self.tracking(branch)]).map(drop)
    }

    /// Принят ли этот pull request. Не узнать — нет: дальше решит код веток.
    pub fn accepted(&self, url: &str) -> bool {
        let state = self.gh(&["pr", "view", url, "--json", "state", "--jq", ".state"]);
        state.is_ok_and(|done| done.code == Some(0) && done.out.trim() == "MERGED")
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
        if address.contains("github") {
            let args = ["pr", "create", "--base", base, "--head", branch, "--title", title, "--body", text];
            left = match self.gh(&args) {
                // Открытый раньше она называет в отказе.
                Ok(done) => match link(&format!("{}\n{}", done.out, done.err)).filter(|url| url.contains("/pull/")) {
                    Some(url) => return Ok(Request::Open(url)),
                    None => why(&done),
                },
                Err(e) => format!("{e:#}"),
            };
        }
        Ok(offered.map_or(Request::Not(left), Request::Offered))
    }

    fn tracking(&self, branch: &str) -> String {
        format!("refs/remotes/{}/{branch}", self.name)
    }

    /// Только имена и вершины, без кода.
    fn heads(&self, branches: &[&str]) -> Result<BTreeMap<String, String>> {
        let names: Vec<String> = branches.iter().map(|b| format!("refs/heads/{b}")).collect();
        let mut args = vec!["ls-remote", "--", &self.name];
        args.extend(names.iter().map(String::as_str));
        let done = self.work.far(&args)?;
        ensure!(done.code == Some(0), "{}", why(&done));
        let all = done.out.lines().filter_map(|line| line.split_once('\t'));
        // Имя git сравнивает с конца: `x/refs/heads/a` ему тоже `refs/heads/a`.
        let ours = all.filter(|(_, name)| names.iter().any(|n| n == name));
        Ok(ours.map(|(tip, name)| (name["refs/heads/".len()..].to_owned(), tip.to_owned())).collect())
    }

    fn send(&self, spec: &str, lease: Option<&str>) -> Sent {
        let mut args = vec!["push", "--porcelain", "--no-follow-tags", "--recurse-submodules=no"];
        args.extend(lease);
        args.extend(["--", &self.name, spec]);
        let done = match self.work.far(&args) {
            Ok(done) => done,
            Err(e) => return Sent::Refused(format!("{e:#}")),
        };
        if done.code == Some(0) {
            return Sent::Done(done.err.lines().filter(|l| l.starts_with("remote:")).find_map(link));
        }
        let behind = ["(fetch first)", "(non-fast-forward)", "(stale info)"];
        let refused = done.out.lines().find(|l| l.starts_with('!'));
        match refused {
            Some(line) if behind.iter().any(|mark| line.contains(mark)) => Sent::Behind,
            _ => Sent::Refused(why(&done)),
        }
    }
}

/// Отправляет ветку и говорит, что вышло. `false` — на сервере в ней есть чужое, и его нужно сначала забрать. Любой
/// другой отказ слиянию не мешает: здесь работа уже есть и уйдёт со следующей отправкой.
pub fn deliver(work: &Work, commit: &str, branch: &str, say: &dyn Fn(&str)) -> Result<bool> {
    let Some(remote) = Remote::of(work)? else {
        say(words::NO_SERVER);
        return Ok(true);
    };
    if remote.known(branch)?.as_deref() == Some(commit) {
        return Ok(true);
    }
    match remote.push(commit, branch) {
        Sent::Done(_) => say(&words::sent(branch, &remote.name)),
        Sent::Behind => return Ok(false),
        Sent::Refused(why) => say(&words::not_sent(branch, &remote.name, &why)),
    }
    Ok(true)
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
}
