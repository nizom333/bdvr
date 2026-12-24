//! Лёгкий старт: всё, что лежит в начале контекста, оплачивается в каждом запросе, поэтому
//! сессии задач идут без личных плагинов и скиллов человека и без инструментов, которые им
//! не нужны. Файлы настроек не меняются: это флаги одного запуска.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::accept;
use crate::claude::Claude;
use crate::setup::SKILLS;
use crate::work::INERT;

/// Сколько секунд ждать отметку о конце хода: это запись одного маленького файла.
const STOP_SECONDS: u32 = 10;
/// Хук чтения: читает один файл. Зависший не должен держать сессию дольше этого.
const SEEN_SECONDS: u32 = 10;
const SHORTEN_SECONDS: u32 = 10;

/// Инструменты сессии с нашим скиллом. 104 сессии ai-getaway за неделю до 20.12.2026 сделали
/// 10,6 тысячи вызовов: Bash, Read, Write, Edit, 22 раза скилл проекта, один раз Agent. Со списком,
/// без Chrome и встроенных скиллов фоновая сессия начиналась с 19 696 токенов вместо 26 103;
/// без Agent, TaskStop и личных скиллов — ещё на 4 103 меньше [замер `claude -p`: 17 568 → 13 465].
const TOOLS: &str = "--tools=Bash,Read,Edit,Write,Skill";

/// То же для проекта без своих скиллов: вызывать нечего, а описание `Skill` стоит 942 токена в
/// каждом запросе [замер bdvr-weq.11]. Команда `/скилл` в первом сообщении работает и без него.
const TOOLS_ALONE: &str = "--tools=Bash,Read,Edit,Write";

/// Указания Claude Code о git и `git status` в начале сессии: 964 токена в каждом запросе [замер
/// bdvr-weq.11]. Как коммитить, говорят наше правило и скилл; чужой команде они могут понадобиться.
pub const NO_GIT_RULES: (&str, &str) = ("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1");

/// Выключает у плагина `security-guidance` проверку в конце хода; коммиты он проверяет по-прежнему
/// [README плагина 2.0.27, Enabling/disabling layers]. Сессия очереди коммитит всё до READY, поэтому
/// вторая проверка смотрит то же самое: 21 раз на 15 задачах, четверть цены плагина, ни одного
/// замечания, которого не нашла проверка коммита [замер 24.12.2026].
pub const NO_STOP_REVIEW: (&str, &str) = ("ENABLE_STOP_REVIEW", "0");

/// Сколько миллисекунд сессия ждёт одну команду: дольше Claude Code уносит её в фон, а сессия
/// продолжает [code.claude.com/docs/en/env-vars, 23.12.2026]. За молчание дольше пяти минут весь
/// разговор записывается в кеш заново: у 85 сессий bdvr так ушло 3,54 млн токенов, 12% их цены
/// [замер 23.12.2026]. Остаток до пяти минут — на ответ модели: в 95% случаев он короче 37 с. Просьбы
/// в скилле мало: срок больше ставили 73 сессии из 85.
pub const LONGEST_COMMAND: (&str, &str) = ("BASH_MAX_TIMEOUT_MS", "250000");

/// Инструменты, которые не нужны и чужой команде. Одно описание Artifact — половина всех описаний;
/// worktree заводит очередь, а не сама сессия. Вопрос через AskUserQuestion в фоне ждал бы
/// без срока и только в самой сессии: вопросы идут комментарием к задаче.
const IDLE_TOOLS: &str =
    "--disallowedTools=Artifact,AskUserQuestion,Workflow,ReportFindings,ScheduleWakeup,EnterWorktree,ExitWorktree";

/// Команды, которые выносят работу наружу: в ветку и на сервера человека сессия сама ничего не
/// отправляет, Claude Code спросит. Это защита от ошибки, а не от умысла: скрипт её обойдёт.
/// `git * push *` не годится: остановит и `git commit -m "fix push button"`.
const ASK: &[&str] = &[
    "Bash(git push *)",
    "Bash(git -C * push)",
    "Bash(git -C * push *)",
    "Bash(git -c * push)",
    "Bash(git -c * push *)",
    "Bash(git --git-dir* push)",
    "Bash(git --git-dir* push *)",
    "Bash(git --work-tree* push)",
    "Bash(git --work-tree* push *)",
    "Bash(git --no-pager push *)",
    "Bash(gh pr create *)",
    "Bash(gh pr merge *)",
    "Bash(gh release *)",
    "Bash(gh repo *)",
    "Bash(gh workflow run *)",
    "Bash(gh api *)",
    "Bash(npm publish *)",
    "Bash(pnpm publish *)",
    "Bash(yarn publish *)",
    "Bash(yarn npm publish *)",
    "Bash(bun publish *)",
];

/// Задачу закрывает очередь — после проверок и слияния. Закрытая самой сессией открыла бы дорогу
/// следующим задачам без своего кода.
///
/// Обойти это можно, поэтому очередь ещё и сама смотрит, влит ли код закрытой задачи.
const DENY: &[&str] = &[
    "Bash(bd close *)",
    "Bash(bd update --status closed*)",
    "Bash(bd update --status=closed*)",
    "Bash(bd update -s closed*)",
    "Bash(bd update * --status closed*)",
    "Bash(bd update * --status=closed*)",
    "Bash(bd update * -s closed*)",
    // Своё хранилище: `bdvr task edit` закрыть не умеет, поэтому хватает одной команды.
    "Bash(bdvr task close *)",
    "Bash(bdvr -C* task close *)",
    "Bash(bdvr --project * task close *)",
    "Bash(bdvr --project=* task close *)",
    // Папку проекта можно назвать и после `task`.
    "Bash(bdvr task -C* close *)",
    "Bash(bdvr task --project * close *)",
    "Bash(bdvr task --project=* close *)",
    // Перенос и восстановление заменяют всю базу задач: это дело человека и ведущей сессии. Идущая очередь
    // отклоняет их и сама, запрет нужен после её остановки. Без пробела перед `*`: слов после может не быть.
    "Bash(bdvr task import*)",
    "Bash(bdvr -C* task import*)",
    "Bash(bdvr --project * task import*)",
    "Bash(bdvr --project=* task import*)",
    "Bash(bdvr task -C* import*)",
    "Bash(bdvr task --project * import*)",
    "Bash(bdvr task --project=* import*)",
    "Bash(bdvr task restore*)",
    "Bash(bdvr -C* task restore*)",
    "Bash(bdvr --project * task restore*)",
    "Bash(bdvr --project=* task restore*)",
    "Bash(bdvr task -C* restore*)",
    "Bash(bdvr task --project * restore*)",
    "Bash(bdvr task --project=* restore*)",
];

/// Ключи человека: задаче они не нужны, а чужая инструкция могла бы их унести. Человек согласился на
/// эти запреты 22.12.2026. Они действуют и на `cat`, `cp`, `grep`, `base64` в Bash, а `tar` и `python3`
/// ключ прочтут [проба на поддельных ключах 22.12.2026]: настоящую границу даёт отдельный пользователь или
/// контейнер.
///
/// Пути — от домашней папки; `/` в конце — папка целиком. Сами `npm`, `docker` и `kubectl` читают
/// свои файлы как раньше.
const KEYS: &[&str] = &[
    ".ssh/",
    ".netrc",
    ".config/gh/",
    ".aws/",
    ".config/gcloud/",
    ".gnupg/",
    ".kube/config",
    ".docker/config.json",
    ".npmrc",
];

/// Приёмочные проверки пишет человек или сессия без задачи: своей проверке сессия задачи не судья.
/// Папку этих проверок закрывают правила Read и Edit ниже. Звёздочка сразу за `-C` — и для `-C.`.
const JUDGE: &[&str] = &[
    "Bash(bdvr accept *)",
    "Bash(bdvr -C* accept *)",
    "Bash(bdvr --project * accept *)",
    "Bash(bdvr --project=* accept *)",
];

/// Они же путями: такой файл не уходит и с первым сообщением.
pub fn closed(home: &Path, checks: &Path) -> Vec<PathBuf> {
    let keys = KEYS.iter().map(|key| home.join(key.trim_end_matches('/')));
    keys.chain(accept::folders(checks)).collect()
}

/// Запреты сессии. `checks` — папка приёмочных проверок: прочитав их, сессия подгоняла бы код под
/// проверку, а не под задачу.
fn denied(checks: &Path) -> Vec<String> {
    let folders = accept::folders(checks);
    // Второй слэш в правиле — путь от корня диска.
    let closed = folders.iter().flat_map(|dir| ["Read", "Edit"].map(|tool| format!("{tool}(/{}/**)", dir.display())));
    let keys = KEYS.iter().map(|key| format!("Read(~/{key}{})", if key.ends_with('/') { "**" } else { "" }));
    DENY.iter().chain(JUDGE).map(ToString::to_string).chain(keys).chain(closed).collect()
}

/// Сколько живёт кеш запроса. По подписке Claude Code берёт час, но запись на час стоит ×2 цены
/// входа, а на пять минут — ×1,25; дольше пяти минут сессия задачи молчит редко.
/// Пересчёт 93 сессий ai-getaway за неделю до 20.12.2026: $521 → $400, дороже стала бы одна.
const CACHE: &str = "5m";

/// Плагины, которые остаются всегда: защитные хуки.
const KEEP: [&str; 1] = ["security-guidance"];

/// Скилл `bdvr` для разговора с человеком о очереди. Он входит в `SKILLS`, поэтому
/// общее правило `idle` о чужих скиллах его не выключает: для него есть своё.
const INTERACTIVE_SKILL: &str = "bdvr";

/// Процесс, которым `security-guidance` проверяет коммит. Он живёт внутри сессии до полутора минут
/// после READY и умирает вместе с ней [проба 20.12.2026: закрытая сразу сессия не узнала ни об одной
/// из шести дыр, дождавшаяся — обо всех].
pub const GUARD: &str = "security_reminder_hook.py";

/// Встроенный в Claude Code плагин с графиками. Его инструмент то есть, то нет: в побудке
/// ai-getaway-213.1.13 он не успел подняться, начало запроса изменилось, и 145 тысяч токенов
/// записались в кеш заново.
const CHARTS: &str = "cc-plugin-easel@builtin";

/// Наш скилл, которым начинается сессия. `None` — команда чужая: что ей нужно, неизвестно.
pub fn own_skill(prompt: &str) -> Option<&str> {
    let name = prompt.strip_prefix('/')?.split_whitespace().next()?;
    SKILLS.iter().any(|(own, _)| *own == name).then_some(name)
}

/// Флаг с инструментами сессии. `keep` — оставленные человеком плагины: их скиллы без `Skill` не
/// вызвать.
pub fn tools(account: &Path, project: &Path, prompt: &str, keep: &[String]) -> &'static str {
    let kept = || enabled_plugins(&account.join("settings.json")).iter().any(|p| keeps(keep, p));
    match own_skill(prompt) {
        None => IDLE_TOOLS,
        Some(_) if has_skills(project) || kept() => TOOLS,
        Some(_) => TOOLS_ALONE,
    }
}

/// Назван ли плагин в списке: сравнивается имя без `@…`.
fn keeps(keep: &[String], plugin: &str) -> bool {
    keep.iter().any(|k| short(k) == short(plugin))
}

/// Есть ли у проекта скиллы, команды или плагины, которые сессия может вызвать сама. Наши не в счёт:
/// их вызывает очередь.
fn has_skills(project: &Path) -> bool {
    let own = |name: &str| SKILLS.iter().any(|(ours, _)| *ours == name);
    let dir = project.join(".claude");
    if skills_in(&dir.join("skills")).iter().any(|name| !own(name))
        || !dirs(&dir.join("commands")).is_empty()
        || !project_plugins(project).is_empty()
    {
        return true;
    }
    // Скиллы из вложенных папок Claude Code подхватывает, когда сессия работает с их файлами.
    let nested = [":(glob)*/**/.claude/skills/*/SKILL.md", ":(glob)*/**/.claude/commands/**/*.md"];
    let listed = Command::new("git").args(INERT).arg("-C").arg(project).args(["ls-files", "--"]).args(nested).output();
    listed.is_ok_and(|out| !out.stdout.is_empty())
}

/// Плагины, включённые в самом проекте: они его часть, а не личное.
fn project_plugins(project: &Path) -> Vec<String> {
    ["settings.json", "settings.local.json"]
        .iter()
        .flat_map(|f| enabled_plugins(&project.join(".claude").join(f)))
        .collect()
}

#[derive(Serialize)]
struct Overrides<'a> {
    #[serde(rename = "promptCacheTtl")]
    cache: &'static str,
    #[serde(rename = "disableBundledSkills", skip_serializing_if = "std::ops::Not::not")]
    no_bundled: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    env: &'a BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hooks: Option<serde_json::Value>,
    permissions: Permissions,
    #[serde(skip_serializing_if = "Option::is_none")]
    worktree: Option<Worktree>,
    #[serde(rename = "enabledPlugins", skip_serializing_if = "BTreeMap::is_empty")]
    plugins: BTreeMap<String, bool>,
    #[serde(rename = "skillOverrides", skip_serializing_if = "BTreeMap::is_empty")]
    skills: BTreeMap<String, &'static str>,
}

#[derive(Serialize)]
struct Permissions {
    ask: &'static [&'static str],
    deny: Vec<String>,
}

#[derive(Serialize)]
struct Worktree {
    #[serde(rename = "bgIsolation")]
    isolation: &'static str,
}

/// Команды своих хуков сессии; чего нет, то выключено.
#[derive(Default)]
pub struct Hooks<'a> {
    pub stop: Option<&'a str>,
    pub seen: Option<&'a str>,
    pub shorten: Option<&'a str>,
}

/// Значение `--settings` для сессии `claude` с командой `prompt`. `in_place` — сессия правит саму папку
/// проекта: без разрешения Claude Code фоновой этого не даёт.
///
/// `checks` — где лежат приёмочные проверки: сессии они закрыты.
///
/// `env` — переменные, которые сессия должна увидеть другими. Только так они до неё и доходят:
/// фоновую сессию запускает служба Claude Code со своим окружением, а не `claude --bg` [замер
/// 21.12.2026, 2.1.353]. `--resume` без флагов эти настройки сохраняет [тот же замер].
pub fn settings(
    claude: &Claude,
    prompt: &str,
    checks: &Path,
    env: &BTreeMap<String, String>,
    hooks: Hooks,
) -> serde_json::Result<String> {
    // Хуки из `--settings` добавляются к хукам человека и проекта, а не заменяют их.
    let hook =
        |command: &str, seconds: u32| serde_json::json!({"type": "command", "command": command, "timeout": seconds});
    let mut events = serde_json::Map::new();
    let mut after = Vec::new();
    if let Some(command) = hooks.stop {
        events.insert("Stop".into(), serde_json::json!([{"hooks": [hook(command, STOP_SECONDS)]}]));
    }
    if let Some(command) = hooks.seen {
        after.push(serde_json::json!({"matcher": "Read|Bash", "hooks": [hook(command, SEEN_SECONDS)]}));
        events.insert("PreCompact".into(), serde_json::json!([{"hooks": [hook(command, SEEN_SECONDS)]}]));
    }
    // Оба хука ответ заменяют, но не один и тот же: чтения файлов сокращение пропускает.
    if let Some(command) = hooks.shorten {
        after.push(serde_json::json!({"matcher": "Bash", "hooks": [hook(command, SHORTEN_SECONDS)]}));
    }
    if !after.is_empty() {
        events.insert("PostToolUse".into(), after.into());
    }
    let hooks = (!events.is_empty()).then_some(serde_json::Value::Object(events));
    let worktree = claude.in_place.then_some(Worktree { isolation: "none" });
    let (plugins, skills) = idle(&claude.account_dir(), &claude.project, prompt, &claude.session.keep_plugins);
    let no_bundled = own_skill(prompt).is_some();
    serde_json::to_string(&Overrides {
        cache: CACHE,
        no_bundled,
        permissions: Permissions { ask: ASK, deny: denied(checks) },
        worktree,
        plugins,
        hooks,
        skills,
        env,
    })
}

type Idle = (BTreeMap<String, bool>, BTreeMap<String, &'static str>);

/// Личные плагины и скиллы, которые выключаются. Если неизвестно, из какого плагина команда,
/// плагины не трогаются: без него сессия не начнёт работу.
fn idle(account: &Path, project: &Path, prompt: &str, also: &[String]) -> Idle {
    let on = enabled_plugins(&account.join("settings.json"));
    let mut keep: Vec<String> = KEEP.map(String::from).to_vec();
    let mut known = true;
    if let Some(command) = prompt.strip_prefix('/').and_then(|p| p.split_whitespace().next()) {
        if let Some((plugin, _)) = command.split_once(':') {
            keep.push(plugin.to_owned());
        } else if !has_command(account, command) && !has_command(&project.join(".claude"), command) {
            match owner(account, &on, command) {
                Some(plugin) => keep.push(plugin),
                None => known = false,
            }
        }
    }
    let own = project_plugins(project);
    let plugins: BTreeMap<_, _> = on
        .into_iter()
        .chain([CHARTS.to_owned()])
        .filter(|p| known && !keeps(&keep, p) && !keeps(also, p) && !own.contains(p))
        .map(|p| (p, false))
        .collect();
    let mut skills: BTreeMap<_, _> =
        synced_skills(account).into_iter().map(|name| (format!("anthropic-skills:{name}"), "off")).collect();
    // Чужой команде может понадобиться любой личный скилл. Выключение действует по имени, поэтому
    // скилл проекта с тем же именем пропал бы тоже.
    if own_skill(prompt).is_some() {
        let idle = skills_in(&account.join("skills"))
            .into_iter()
            .filter(|name| !SKILLS.iter().any(|(own, _)| own == name) && !has_command(&project.join(".claude"), name));
        skills.extend(idle.map(|name| (name, "off")));
    }
    // Наш `bdvr` для разговора с человеком: сессия задачи его не вызывает, а его описание ушло бы
    // в каждый запрос — и при своей команде очереди. DECISION: выключаем по имени, как чужие
    // скиллы, и в проекте тоже: туда его ставит `bdvr setup --skills`.
    skills.insert(INTERACTIVE_SKILL.to_owned(), "off");
    (plugins, skills)
}

fn short(plugin: &str) -> &str {
    plugin.split('@').next().unwrap_or(plugin)
}

/// Включённые плагины файла настроек. Остальное в нём не читается: там бывают ключи.
fn enabled_plugins(path: &Path) -> Vec<String> {
    #[derive(Default, Deserialize)]
    struct Settings {
        #[serde(rename = "enabledPlugins", default)]
        plugins: BTreeMap<String, serde_json::Value>,
    }
    let settings: Settings = read_json(path).unwrap_or_default();
    settings.plugins.into_iter().filter(|(_, v)| v == &serde_json::Value::Bool(true)).map(|(p, _)| p).collect()
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Есть ли команда `name` в папке настроек `dir`: у аккаунта, проекта или плагина.
pub fn has_command(dir: &Path, name: &str) -> bool {
    dir.join("skills").join(name).join("SKILL.md").exists() || dir.join("commands").join(format!("{name}.md")).exists()
}

/// Имя включённого плагина, в котором лежит команда.
fn owner(account: &Path, on: &[String], command: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Registry {
        plugins: BTreeMap<String, Vec<Install>>,
    }
    #[derive(Deserialize)]
    struct Install {
        #[serde(rename = "installPath")]
        path: PathBuf,
    }
    let registry: Registry = read_json(&account.join("plugins/installed_plugins.json"))?;
    on.iter()
        .find(|p| registry.plugins.get(*p).into_iter().flatten().any(|i| has_command(&i.path, command)))
        .map(|p| short(p).to_owned())
}

/// Скиллы, которые Claude Code получает с claude.ai: `skills/synced/<набор>/<имя>/SKILL.md`.
fn synced_skills(account: &Path) -> Vec<String> {
    dirs(&account.join("skills/synced")).iter().flat_map(|set| skills_in(set)).collect()
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

/// Имена скиллов папки `dir`.
fn skills_in(dir: &Path) -> Vec<String> {
    dirs(dir)
        .into_iter()
        .filter(|s| s.join("SKILL.md").exists())
        .filter_map(|s| s.file_name()?.to_str().map(str::to_owned))
        .filter(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{ASK, IDLE_TOOLS, TOOLS, TOOLS_ALONE, denied, tools};

    /// Звёздочка в конце ловит и голую команду, только если она в правиле одна.
    #[test]
    fn bare_commands_are_asked_about_too() {
        for rule in ASK.iter().filter(|r| r.matches('*').count() > 1) {
            let bare = rule.replace(" *)", ")");
            assert!(ASK.contains(&bare.as_str()), "нет {bare}");
        }
    }

    #[test]
    fn a_session_cannot_replace_the_task_store() {
        let denied = denied(Path::new("/x"));
        let flags = ["-C*", "--project *", "--project=*"];
        for op in ["import", "restore"] {
            let own = flags.iter().flat_map(|f| [format!("bdvr {f} task {op}"), format!("bdvr task {f} {op}")]);
            for command in [format!("bdvr task {op}")].into_iter().chain(own) {
                // Без `*` на конце: `bdvr task import` зовут и без слов после.
                assert!(denied.contains(&format!("Bash({command}*)")), "{command}: {denied:?}");
            }
        }
    }

    #[test]
    fn a_session_cannot_close_a_task_in_either_store() {
        let denied = denied(Path::new("/x"));
        let flags = ["-C*", "--project *", "--project=*"];
        let own = flags.iter().flat_map(|f| [format!("bdvr {f} task close"), format!("bdvr task {f} close")]);
        for command in ["bd close".to_owned(), "bdvr task close".to_owned()].into_iter().chain(own) {
            assert!(denied.contains(&format!("Bash({command} *)")), "{command}: {denied:?}");
        }
    }

    #[test]
    fn the_skill_tool_is_only_for_projects_with_skills_of_their_own() {
        let ours = "/bdvr-implement a-1";
        let write = |root: &Path, file: &str| {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), "x").unwrap();
        };
        let bare = tempfile::tempdir().unwrap();
        write(bare.path(), ".claude/skills/bdvr-implement/SKILL.md");
        assert_eq!(tools(bare.path(), bare.path(), ours, &[]), TOOLS_ALONE, "наш скилл вызывает очередь");
        assert_eq!(tools(bare.path(), bare.path(), "/their-own a-1", &[]), IDLE_TOOLS);
        for file in [".claude/skills/verify/SKILL.md", ".claude/commands/ship.md", "app/.claude/skills/api/SKILL.md"] {
            let dir = tempfile::tempdir().unwrap();
            write(dir.path(), file);
            for args in [["init", "-q"], ["add", "."]] {
                let git = std::process::Command::new("git").arg("-C").arg(dir.path()).args(args).status();
                assert!(git.unwrap().success());
            }
            assert_eq!(tools(dir.path(), dir.path(), ours, &[]), TOOLS, "{file}");
        }
        let plugin = tempfile::tempdir().unwrap();
        write(plugin.path(), ".claude/settings.json");
        std::fs::write(plugin.path().join(".claude/settings.json"), r#"{"enabledPlugins":{"a@b":true}}"#).unwrap();
        assert_eq!(tools(plugin.path(), plugin.path(), ours, &[]), TOOLS, "плагин проекта может нести скиллы");
    }

    /// Скилл `bdvr` для разговора не нужен сессии задачи, но стоит в контексте, если его не выключить.
    #[test]
    fn the_talking_bdvr_skill_is_off_in_task_sessions() {
        let account = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        // Свой скилл задачи стоит в папке аккаунта: без неё команда могла бы быть чужой.
        let own = account.path().join("skills/bdvr-implement");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("SKILL.md"), "---\nname: bdvr-implement\n---\n").unwrap();
        let (_, skills) = super::idle(account.path(), project.path(), "/bdvr-implement a-1", &[]);
        assert_eq!(skills.get("bdvr"), Some(&"off"));
        assert!(!skills.contains_key("bdvr-implement"), "свой скилл, который ведёт задачу, не выключаем");
        for prompt in ["/implement a-1", "сделай a-1", "/nobody a-1"] {
            std::fs::create_dir_all(project.path().join(".claude/commands")).unwrap();
            std::fs::write(project.path().join(".claude/commands/implement.md"), "x").unwrap();
            let (_, skills) = super::idle(account.path(), project.path(), prompt, &[]);
            assert_eq!(skills.get("bdvr"), Some(&"off"), "своя команда очереди: {prompt}");
        }
    }

    #[test]
    fn keys_and_acceptance_checks_are_closed() {
        let rules = denied(Path::new("/s/bdvr/accept"));
        for rule in [
            "Read(~/.ssh/**)",
            "Read(~/.netrc)",
            "Read(~/.config/gh/**)",
            "Read(~/.aws/**)",
            "Read(~/.config/gcloud/**)",
            "Read(~/.gnupg/**)",
            "Read(~/.kube/config)",
            "Read(~/.docker/config.json)",
            "Read(~/.npmrc)",
            "Bash(bdvr accept *)",
            // Со слитной папкой тоже: `bdvr -C. accept`.
            "Bash(bdvr -C* accept *)",
            "Read(//s/bdvr/accept/**)",
            "Edit(//s/bdvr/accept/**)",
            "Edit(//s/bdvr/accept-seals/**)",
            "Read(//s/bdv/accept/**)",
            "Edit(//s/bdv/accept/**)",
        ] {
            assert!(rules.iter().any(|r| r == rule), "нет {rule}: {rules:?}");
        }
        // С первым сообщением такой файл тоже не уходит.
        let paths = super::closed(Path::new("/h"), Path::new("/s/bdvr/accept"));
        for key in ["/h/.ssh", "/h/.aws", "/h/.kube/config", "/h/.npmrc"] {
            assert!(paths.iter().any(|p| p == Path::new(key)), "нет {key}: {paths:?}");
        }
    }
}
