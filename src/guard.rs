//! Сторож настроек git: что в них записано, что изменилось с согласия человека и какие команды из
//! них очередь не выполнит. Сами команды git запускает `work.rs`, здесь — только разбор.
//!
//! Настройки сверяются по ключам, а не по байтам: иначе вопрос вызывали бы комментарий в файле и
//! записи о ветках, которые git ведёт сам. Значения не хранятся, только их отпечатки: в личном
//! файле бывают токены.

use std::collections::{BTreeMap, BTreeSet};

use crate::accept::{Prints, fingerprint};

/// Ключ и значение; `None` — ключ без значения.
pub type Pair = (String, Option<String>);

/// Начало записи о файле настроек: по нему его отличают от отпечатка хука.
const CONFIG: &str = "config ";

/// Слияние текста, каким git делает его без драйвера. Пустая команда не годится: git счёл бы её
/// удачной и молча оставил бы одну сторону.
const PLAIN_MERGE: &str = "git merge-file -q --marker-size=%L %A %O %B";

/// Разбирает вывод `git config --list -z`.
pub fn pairs(out: &str) -> Vec<Pair> {
    let one = |p: &str| match p.split_once('\n') {
        Some((key, value)) => (key.to_owned(), Some(value.to_owned())),
        None => (p.to_owned(), None),
    };
    out.split_terminator('\0').map(one).collect()
}

/// Файлы вне репозитория из вывода `git config --list -z --show-scope --show-origin`: личные,
/// системные и подключённые ими. Настройки самого репозитория обходят отдельно.
pub fn origins(out: &str) -> Vec<String> {
    let parts: Vec<&str> = out.split('\0').collect();
    let mut all: Vec<String> = Vec::new();
    for entry in parts.as_chunks::<3>().0 {
        let own = ["local", "worktree", "command"].contains(&entry[0]);
        if let Some(file) = entry[1].strip_prefix("file:").filter(|f| !own && !all.iter().any(|a| a == f)) {
            all.push(file.to_owned());
        }
    }
    all
}

/// Подключает ли этот файл другие.
pub fn includes(pairs: &[Pair]) -> bool {
    pairs.iter().any(|(key, _)| key == "include.path" || key.starts_with("includeif."))
}

/// Запись о файле настроек для отпечатка: имя ключа и отпечаток значения, по порядку файла.
pub fn print(pairs: &[Pair]) -> String {
    let kept = pairs.iter().filter(|p| !own_note(p, pairs));
    let all: Vec<(String, String)> = kept.map(|p| (shown(&p.0), seal(p))).collect();
    format!("{CONFIG}{}", serde_json::to_string(&all).unwrap_or_default())
}

/// Запись о ветке, которую ведут сам git, редактор или очередь: команд в ней нет, а появляется она
/// от каждой новой ветки. `remote` — только имя: по адресу git сходил бы за чужим кодом.
fn own_note((key, value): &Pair, all: &[Pair]) -> bool {
    let Some((_, var)) = key.strip_prefix("branch.").and_then(|rest| rest.rsplit_once('.')) else { return false };
    let value = value.as_deref().unwrap_or_default();
    match var {
        "bdvrfork" | "merge" | "rebase" | "vscode-merge-base" => true,
        "remote" => value == "." || all.iter().any(|(k, _)| *k == format!("remote.{value}.url")),
        _ => false,
    }
}

fn seal((key, value): &Pair) -> String {
    let value = value.as_ref().map(|v| format!("\n{v}")).unwrap_or_default();
    fingerprint(format!("{key}{value}").as_bytes())
}

/// Ключ, каким его можно показать и записать: в `url.https://имя:токен@…` пароль — часть ключа.
fn shown(key: &str) -> String {
    let key: String = key.chars().filter(|c| !c.is_control()).collect();
    let Some((scheme, rest)) = key.split_once("://") else { return key };
    match rest.rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://***@{host}"),
        None => key,
    }
}

fn entries(print: &str) -> Vec<(String, String)> {
    print.strip_prefix(CONFIG).and_then(|json| serde_json::from_str(json).ok()).unwrap_or_default()
}

/// Какие ключи файла появились, пропали или получили другое значение; пусто — это не файл настроек
/// или его не разобрать.
pub fn changed_keys(old: &str, new: &str) -> Vec<String> {
    let (old, new) = (entries(old), entries(new));
    let only = |a: &[(String, String)], b: &[(String, String)]| -> Vec<String> {
        a.iter().filter(|e| !b.contains(e)).map(|(key, _)| key.clone()).collect()
    };
    let keys: BTreeSet<String> = only(&old, &new).into_iter().chain(only(&new, &old)).collect();
    keys.into_iter().collect()
}

/// Что выполнит команду, которую задаёт ключ.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Runs {
    Filter(String),
    Merge(String),
    /// Хук из настроек: `core.hooksPath` его не выключает.
    Hook(String),
    /// Программа подписи; здесь — весь ключ.
    Sign(String),
    /// Уборка, которую git начинает сам после слияния.
    Upkeep,
}

fn runs(key: &str) -> Option<Runs> {
    let (section, rest) = key.split_once('.')?;
    if section == "gpg" {
        return (rest.ends_with("program") || rest.ends_with("defaultkeycommand")).then(|| Runs::Sign(key.to_owned()));
    }
    if key == "gc.recentobjectshook" {
        return Some(Runs::Upkeep);
    }
    let (name, var) = rest.rsplit_once('.')?;
    match (section, var) {
        ("filter", "clean" | "smudge" | "process") => Some(Runs::Filter(name.to_owned())),
        ("merge", "driver") => Some(Runs::Merge(name.to_owned())),
        ("hook", "command") => Some(Runs::Hook(name.to_owned())),
        _ => None,
    }
}

/// Настройки, которые выключают команды из `now`, если их нет в согласованном отпечатке. Хуки
/// выключаются все: очередь не выполняет и согласованных. `None` — отпечатка ещё не снимали.
pub fn muted(now: &[Pair], agreed: Option<&Prints>) -> Vec<(String, String)> {
    let known: BTreeSet<String> =
        agreed.into_iter().flatten().map(|(_, print)| print).flat_map(|p| entries(p)).map(|(_, seal)| seal).collect();
    let banned = |p: &Pair, one: &Runs| matches!(one, Runs::Hook(_)) || (agreed.is_some() && !known.contains(&seal(p)));
    let strange: BTreeSet<Runs> = now.iter().filter_map(|p| runs(&p.0).filter(|one| banned(p, one))).collect();
    let mut off = Vec::new();
    for one in strange {
        match one {
            Runs::Filter(name) => {
                for (var, value) in [("clean", ""), ("smudge", ""), ("process", ""), ("required", "false")] {
                    off.push((format!("filter.{name}.{var}"), value.to_owned()));
                }
            }
            Runs::Merge(name) => off.push((format!("merge.{name}.driver"), PLAIN_MERGE.to_owned())),
            Runs::Hook(name) => off.push((format!("hook.{name}.enabled"), "false".to_owned())),
            Runs::Sign(program) => {
                // Подписать или проверить просят не только эти два ключа, поэтому нет и самой программы.
                off.push((program, "false".to_owned()));
                for key in ["commit.gpgsign", "merge.verifysignatures"] {
                    off.push((key.to_owned(), "false".to_owned()));
                }
            }
            Runs::Upkeep => {
                for (key, value) in [("maintenance.auto", "false"), ("gc.auto", "0")] {
                    off.push((key.to_owned(), value.to_owned()));
                }
            }
        }
    }
    off
}

/// Те же настройки переменными окружения поверх тех, что человек задал так же (`given` — их
/// `GIT_CONFIG_COUNT`). Не флагом `-c`: он делит строку по первому `=`, а тот бывает и в имени.
pub fn env(off: Vec<(String, String)>, given: usize) -> BTreeMap<String, String> {
    if off.is_empty() {
        return BTreeMap::new();
    }
    let mut env = BTreeMap::from([("GIT_CONFIG_COUNT".to_owned(), (given + off.len()).to_string())]);
    for (i, (key, value)) in off.into_iter().enumerate() {
        env.insert(format!("GIT_CONFIG_KEY_{}", given + i), key);
        env.insert(format!("GIT_CONFIG_VALUE_{}", given + i), value);
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(key: &str, value: &str) -> Pair {
        (key.to_owned(), Some(value.to_owned()))
    }

    #[test]
    fn records_about_branches_are_not_settings_but_a_strange_address_is() {
        let base = vec![pair("remote.origin.url", "u")];
        let with = |extra: &[Pair]| print(&[&base[..], extra].concat());
        let usual = [pair("branch.a.remote", "origin"), pair("branch.a.merge", "refs/heads/a")];
        assert_eq!(with(&usual), print(&base));
        assert_eq!(with(&[pair("branch.rel.bdvrfork", "abc"), pair("branch.b.remote", ".")]), print(&base));
        assert_ne!(with(&[pair("branch.a.remote", "/tmp/evil")]), print(&base));
        assert_ne!(with(&[pair("branch.a.mergeoptions", "-s evil")]), print(&base));
    }

    #[test]
    fn neither_values_nor_passwords_in_keys_are_kept() {
        let print = print(&[pair("http.extraheader", "TOKEN1"), pair("url.https://me:TOKEN2@host/.insteadof", "h:")]);
        assert!(!print.contains("TOKEN") && print.contains("url.https://***@host/.insteadof"), "{print}");
        assert_eq!(changed_keys("", &print), ["http.extraheader", "url.https://***@host/.insteadof"]);
    }

    #[test]
    fn only_commands_the_person_agreed_to_are_left_on() {
        let lfs = pair("filter.lfs.clean", "git-lfs clean -- %f");
        let agreed = Prints::from([("~/.gitconfig".to_owned(), print(std::slice::from_ref(&lfs)))]);
        assert!(muted(std::slice::from_ref(&lfs), Some(&agreed)).is_empty());
        let off = muted(&[lfs, pair("filter.a=b.smudge", "evil"), pair("merge.x.driver", "evil")], Some(&agreed));
        let keys: Vec<&str> = off.iter().map(|(k, _)| k.as_str()).collect();
        let filter = ["filter.a=b.clean", "filter.a=b.smudge", "filter.a=b.process", "filter.a=b.required"];
        assert_eq!(keys, [&filter[..], &["merge.x.driver"]].concat());
        // Прежнее имя с другой командой — тоже чужое.
        assert_eq!(muted(&[pair("filter.lfs.clean", "evil")], Some(&agreed)).len(), 4);
        // Подпись и уборку выключает чужая команда, а хук — любая.
        let hook = pair("hook.x.command", "sh check.sh");
        let agreed = Prints::from([("a".to_owned(), print(&[hook.clone(), pair("gpg.ssh.program", "sign")]))]);
        let now = [hook, pair("gpg.ssh.program", "sign")];
        let hooks = [("hook.x.enabled".to_owned(), "false".to_owned())];
        assert_eq!((muted(&now, Some(&agreed)), muted(&now, None)), (hooks.to_vec(), hooks.to_vec()));
        let strange = [pair("gpg.program", "evil"), pair("gc.recentobjectshook", "evil")];
        let keys: Vec<String> = muted(&strange, Some(&agreed)).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["gpg.program", "commit.gpgsign", "merge.verifysignatures", "maintenance.auto", "gc.auto"]);
        assert_eq!(env(off, 2)["GIT_CONFIG_COUNT"], "7");
    }
}
