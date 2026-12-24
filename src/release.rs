//! Выпуск версии: рабочая ветка целиком уходит в ветку выпусков, и на неё встаёт тег. Модель здесь не нужна: код уже
//! прошёл проверки, когда вливался, и проходит полный прогон ещё раз.

use anyhow::{Result, bail, ensure};

use crate::ending::Ending;
use crate::finish::Outside;
use crate::flow::Push;
use crate::remote::{self, Remote, Sent};
use crate::words;
use crate::work::{Range, Work};

/// Что вышло с выпуском.
#[derive(Debug, PartialEq, Eq)]
pub enum Released {
    Done {
        tag: String,
        commit: String,
    },
    /// Тега нет: почему.
    Not(String),
}

/// Что войдёт в следующий выпуск.
pub struct Pending {
    /// Тег последнего выпуска; `None` — их ещё не было.
    pub last: Option<String>,
    /// Вершины ветки выпусков и рабочей ветки.
    pub range: Range,
    /// Сколько коммитов в рабочей ветке сверх ветки выпусков.
    pub commits: usize,
    /// Сколько коммитов в ветке выпусков после последнего тега: срочное исправление без своей версии.
    pub untagged: usize,
}

pub fn pending(work: &Work, from: &str, to: &str) -> Result<Pending> {
    let range = (work.commit(to)?, work.commit(from)?);
    let count = |from: &str, to: &str| -> Result<usize> {
        let between = format!("{from}..{to}");
        Ok(work.git(&work.project, &["rev-list", "--count", &between])?.trim().parse()?)
    };
    let last = last(work, &range.0)?;
    let untagged = last.as_ref().map(|tag| count(&format!("refs/tags/{tag}"), &range.0)).transpose()?.unwrap_or(0);
    Ok(Pending { last, commits: count(&range.0, &range.1)?, untagged, range })
}

/// Тег последнего выпуска, который есть в этом коммите.
pub fn last(work: &Work, commit: &str) -> Result<Option<String>> {
    let named = work.raw(&work.project, &["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", commit])?;
    Ok((named.code == Some(0)).then(|| named.out.trim().to_owned()))
}

/// Коммит, на котором стоит тег; `None` — такого тега нет.
fn tagged(work: &Work, tag: &str) -> Result<Option<String>> {
    let done = work.raw(&work.project, &["rev-parse", "-q", "--verify", &format!("refs/tags/{tag}^{{commit}}")])?;
    Ok((done.code == Some(0)).then(|| done.out.trim().to_owned()))
}

/// Имя тега: `1.2.0` и `v1.2.0` — одно и то же.
pub fn tag(version: &str) -> Result<String> {
    let number = version.strip_prefix('v').unwrap_or(version);
    let (main, _) = number.split_once(['-', '+']).unwrap_or((number, ""));
    let parts: Vec<&str> = main.split('.').collect();
    let whole = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let safe = number.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)) && !number.contains("..");
    ensure!(parts.len() == 3 && parts.iter().all(whole) && safe, words::bad_version(version));
    Ok(format!("v{number}"))
}

/// Выпускает ветку `from` в `to`. `plain` — чем проверять и что отправлять; ветки в нём не важны. `fix` — выпустить
/// то, что в `to` уже есть: после срочного исправления, без остального из `from`. `done` — что вошло между двумя
/// коммитами, строками для текста тега; первого коммита нет, если выпусков ещё не было.
pub fn run(
    plain: &Ending,
    (from, to): (&str, &str),
    version: &str,
    fix: bool,
    done: &dyn Fn(Option<&str>, &str) -> Vec<String>,
    out: &dyn Outside,
) -> Result<Released> {
    let (tag, work) = (tag(version)?, &plain.work);
    for branch in [from, to] {
        ensure!(work.has(branch)?, "нет ветки {branch}");
    }
    if let Some(commit) = tagged(work, &tag)? {
        bail!("{tag} уже выпущена: {commit}");
    }
    // Срочное исправление из ветки выпусков не должно пропасть из рабочей.
    if let Err(why) = plain.carry(to, from, out)? {
        return Ok(Released::Not(why));
    }
    if !fix && let Err(why) = plain.carry(from, to, out)? {
        return Ok(Released::Not(why));
    }
    let commit = work.commit(to)?;
    let before = last(work, &commit)?.map(|tag| tagged(work, &tag)).transpose()?.flatten();
    let text = words::release_text(&tag, &done(before.as_deref(), &commit));
    // Подпись спросила бы пароль ключа; подписать тег можно и потом.
    work.git(&work.project, &["tag", "-a", "--no-sign", "-m", &text, &tag, &commit])?;
    if plain.flow.push != Push::None {
        send(plain, to, &commit, &tag, out)?;
    }
    Ok(Released::Done { tag, commit })
}

fn send(plain: &Ending, to: &str, commit: &str, tag: &str, out: &dyn Outside) -> Result<()> {
    if !remote::deliver(&plain.work, commit, to, &|text| out.say(text))? {
        out.say(&words::behind(to));
    }
    let Some(remote) = Remote::of(&plain.work)? else { return Ok(()) };
    out.say(&match remote.push_tag(tag).unwrap_or_else(|e| Sent::Refused(format!("{e:#}"))) {
        Sent::Done(_) => words::tag_sent(tag, &remote.name),
        Sent::Behind => words::tag_not_sent(tag, &remote.name, "там уже есть другой"),
        Sent::Refused(why) => words::tag_not_sent(tag, &remote.name, &why),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_three_numbers() {
        assert_eq!(tag("1.2.0").unwrap(), "v1.2.0");
        assert_eq!(tag("v1.2.0-rc.1").unwrap(), "v1.2.0-rc.1");
        for bad in ["", "1.2", "1.2.x", "1.2.0 ", "-1.2.0", "1.2.0-a..b", "1.2.0-~", "v1..2"] {
            assert!(tag(bad).is_err(), "{bad}");
        }
    }
}
