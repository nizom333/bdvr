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

/// Выпускает ветку `from` в `to`. `plain` — чем проверять и что отправлять; ветки в нём те же. `fix` — выпустить то, что
/// в `to` уже есть: после срочного исправления, без остального из `from`. `checked` — прошёл ли уже этот коммит полный
/// прогон: по нему только досылают тег, а новый ставят после своего прогона. `done` — что вошло между двумя коммитами, строками для текста тега; первого коммита нет, если выпусков ещё
/// не было.
pub fn run(
    plain: &Ending,
    (from, to): (&str, &str),
    version: &str,
    fix: bool,
    checked: &dyn Fn(&str) -> bool,
    done: &dyn Fn(Option<&str>, &str) -> Vec<String>,
    out: &dyn Outside,
) -> Result<Released> {
    let (tag, work) = (tag(version)?, &plain.work);
    for branch in [from, to] {
        ensure!(work.has(branch)?, "нет ветки {branch}");
    }
    let here = tagged(work, &tag)?;
    let remote = if plain.flow.push == Push::None { None } else { Remote::of(work)? };
    let remote = remote.map(|remote| remote.under(&plain.flow));
    // Версию могли выпустить и с другого компьютера.
    let there = remote.as_ref().and_then(|remote| match remote.tags() {
        Ok(tags) => Some(tags.contains(&tag)),
        Err(e) => {
            out.say(&words::server_silent(&remote.name, &format!("{e:#}")));
            None
        }
    });
    match (here, there, &remote) {
        // Прошлый раз оборвался на отправке: осталась только она.
        (Some(commit), Some(false), Some(remote)) => {
            // Тег мог поставить и человек, и не здесь: отправка выпустила бы то, чего никто не проверял.
            let held = work.holds(&commit, &work.commit(to)?)?;
            ensure!(held && checked(&commit), words::tag_unproven(&tag, &commit, (!held).then_some(to), &remote.name));
            remote.fetch(&[to])?;
            send(plain, remote, (to, &commit), &tag, out)?;
            return Ok(Released::Done { tag, commit });
        }
        (Some(commit), ..) => bail!("{tag} уже выпущена: {commit}"),
        (None, Some(true), Some(remote)) => bail!(words::tag_taken(&tag, &remote.name)),
        _ => {}
    }
    // Срочное исправление из ветки выпусков не должно пропасть из рабочей. Нечего переносить — саму рабочую проверит
    // следующий шаг, а при `fix` выпускают не её.
    if let Err(why) = plain.carry((to, from), &|_| true, out)? {
        return Ok(Released::Not(why));
    }
    // Записи очереди здесь не годятся: полный прогон вправе при выпуске проверять больше, чем в конце эпика
    // (bdvr-rooms.20: окно меряют, если оно менялось с прошлого тега).
    let ready = match fix {
        true => plain.verify(&work.commit(to)?, to, out)?,
        false => plain.carry((from, to), &|_| false, out)?,
    };
    if let Err(why) = ready {
        return Ok(Released::Not(why));
    }
    // Рабочая ветка теперь вся в ветке выпусков и проверена вместе с ней: на сервере они нужны обе.
    if !fix
        && plain.flow.push != Push::None
        && remote::deliver(work, &plain.flow, &work.commit(from)?, from, &|text| out.say(text))? == Sent::Behind
    {
        out.say(&words::behind(from));
    }
    let commit = work.commit(to)?;
    let before = last(work, &commit)?.map(|tag| tagged(work, &tag)).transpose()?.flatten();
    let text = words::release_text(&tag, &done(before.as_deref(), &commit));
    // Подпись спросила бы пароль ключа; подписать тег можно и потом.
    work.git(&work.project, &["tag", "-a", "--no-sign", "-m", &text, &tag, &commit])?;
    if let Some(remote) = &remote {
        send(plain, remote, (to, &commit), &tag, out)?;
    }
    Ok(Released::Done { tag, commit })
}

/// Отправляет ветку выпусков и тег: один без другой показал бы на сервере выпуск, которого там нет.
fn send(plain: &Ending, remote: &Remote, (to, commit): (&str, &str), tag: &str, out: &dyn Outside) -> Result<()> {
    match remote::deliver(&plain.work, &plain.flow, commit, to, &|text| out.say(text))? {
        Sent::Done(_) => {}
        // Об отказе и о похожем на ключ уже сказано, а о чужих коммитах — нет.
        sent => {
            if sent == Sent::Behind {
                out.say(&words::behind(to));
            }
            out.say(&words::tag_waits(tag, to, &remote.name));
            return Ok(());
        }
    }
    out.say(&match remote.push_tag(tag)? {
        Sent::Done(_) => words::tag_sent(tag, &remote.name),
        Sent::Behind | Sent::Rewritten => words::tag_not_sent(tag, &remote.name, "там уже есть другой"),
        Sent::Refused(why) => words::tag_not_sent(tag, &remote.name, &why),
        Sent::Held(found) => words::tag_held(tag, &remote.name, &found),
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
