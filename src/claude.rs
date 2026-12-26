//! Фоновые сессии Claude Code: запуск, продолжение и список.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::board::Away;
use crate::engine::{Queue, State};
use crate::environ;
use crate::journal::{Journal, Spend};
use crate::model::Issue;
use crate::output;
use crate::pace::{self, Limits};
use crate::price;
use crate::proc::{self, Cmd};
use crate::rules;
use crate::settings::Session;
use crate::stop;
use crate::words;
use crate::{accept, light, rate};

/// Срок ответа `/usage`: он перечитывает переписки за неделю, и на свободной машине это заняло
/// 60–92 с [замер 24.12.2026].
const LIMITS_TIME: Duration = Duration::from_secs(5 * 60);
const ACCOUNT_VAR: &str = "CLAUDE_CONFIG_DIR";
const EFFORT_VAR: &str = "CLAUDE_CODE_EFFORT_LEVEL";
const BEADS_DIR: &str = "BEADS_DIR";

/// Подмены моделей из окружения: с ними «haiku» простой задачи станет любой другой моделью, и
/// цена уровня — тоже. Сессиям очереди их не передаём.
pub const SWAPS: [&str; 3] =
    ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL"];

/// Есть в строке запуска каждой команды Bash, которую запустила сессия [замер 23.12.2026, Claude
/// Code 2.1.356]. Прочие её потомки — `caffeinate`, MCP — живут и без команды.
pub const COMMAND_MARK: &str = "shell-snapshots";

/// Память аккаунта Claude Code: её инструменты и правила добавляют к старту каждой сессии около
/// 2,9 тыс. токенов (замер 21.12.2026: 24 338 с ней, 21 434 без неё) и проходят мимо
/// `--strict-mcp-config` и `--tools`. Сессии задачи она не нужна: всё о задаче — в bd.
/// <https://code.claude.com/docs/en/memory.md>
pub const NO_MEMORY: (&str, &str) = ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");

/// Сколько ждать, пока остановленная сессия закончится.
const STOP_TIME: Duration = Duration::from_secs(20);

/// Сколько раз пробовать разбудить саму сессию, а не копию.
const WAKE_TRIES: u32 = 2;

/// Сколько символов заголовка попадает в имя сессии.
const TITLE: usize = 50;

/// Сколько ждать ответа: пока оценивают сложность, стоит вся очередь, а работу читают рядом с ней.
const ASK_TIME: Duration = Duration::from_secs(10 * 60);

/// Чего нет в начале замеряемой сессии.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Without {
    /// Нашего правила.
    Rule,
    /// Всех CLAUDE.md [code.claude.com/docs/en/env-vars; имя переменной есть в программе 2.1.358].
    Memory,
    /// Read, Edit и Write.
    Files,
}

const NO_CLAUDE_MD: &str = "CLAUDE_CODE_DISABLE_CLAUDE_MDS";

/// Срок пробного запуска: зависшая сессия остановила бы всё сравнение. Число выбрано с запасом, не по замеру.
const TRY_TIME: Duration = Duration::from_secs(90 * 60);
const READ_TIME: Duration = Duration::from_secs(20 * 60);

/// Вопрос модели, на который она отвечает по схеме.
#[derive(Debug)]
pub struct Question<'a> {
    pub prompt: String,
    pub schema: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
    /// Читать не проект, а рабочую копию агента, и не дороже стольких долларов.
    pub stranger: Option<(&'a Path, &'a str)>,
}

/// Ответ `claude -p --output-format json`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    structured_output: Option<Value>,
    total_cost_usd: f64,
    usage: Usage,
    num_turns: u32,
    is_error: bool,
    api_error_status: Option<u16>,
    subtype: String,
    result: Option<String>,
    errors: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
}

impl Answer {
    fn parse(done: &proc::Done) -> Result<Self> {
        serde_json::from_str(&done.out).map_err(|_| {
            let line = proc::first_line(&done.err).or_else(|| proc::first_line(&done.out));
            anyhow!("claude -p: {}", line.unwrap_or("непонятный ответ"))
        })
    }

    fn spend(&self, model: &str) -> Spend {
        let u = &self.usage;
        let mut spend = Spend {
            input: u.input_tokens,
            output: u.output_tokens,
            written: u.cache_creation_input_tokens,
            read: u.cache_read_input_tokens,
            ..Spend::default()
        };
        spend.paid = price::paid(model, &spend);
        spend.micros = (self.total_cost_usd * 1e6).round() as u64;
        spend
    }
}

/// Пробный запуск задачи для сравнения настроек (`bench`).
#[derive(Debug)]
pub struct Trial<'a> {
    pub is: &'a Issue,
    pub prompt: &'a str,
    pub rule: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
    /// Дороже стольких долларов сессия не станет: её остановит сам Claude Code.
    pub cap: u32,
    /// Папка набора: в ней проверки, сессии она закрыта.
    pub closed: &'a Path,
    /// Вместо базы задач — папка, которой нет.
    pub beads: &'a Path,
}

/// Чего стоил пробный запуск.
#[derive(Debug, Clone, Copy)]
pub struct Tried {
    pub spend: Spend,
    pub requests: u32,
}

/// Ответ на вопрос. Отказ модели — тоже ответ: деньги за него уже потрачены.
#[derive(Debug)]
pub struct Reply {
    pub answer: Result<Value, String>,
    /// API отверг сам запрос (имя модели, вход, права): тот же вопрос получит тот же отказ.
    pub lasting: bool,
    /// Токены запроса с ценой по прайсу API, какую назвала сама программа.
    pub spend: Spend,
}

#[derive(Debug, Clone)]
pub struct Claude {
    /// Папка аккаунта, если не основная `~/.claude`.
    pub account: Option<PathBuf>,
    pub home: PathBuf,
    pub project: PathBuf,
    /// Сессии правят саму папку проекта, а не рабочую копию.
    pub in_place: bool,
    /// Папка доски для отметок о конце хода; `None` — сессии этот `Claude` не запускает.
    pub marks: Option<PathBuf>,
    /// Настройки `session.*`.
    pub session: Session,
    /// Сессии прежних очередей на других аккаунтах: `claude` этого аккаунта о них не знает.
    pub away: Vec<Away>,
}

/// `claude agents --json` ответил `null` или ничем: это не пустой список, а никакой.
#[derive(Debug)]
pub struct Unlisted;

impl std::fmt::Display for Unlisted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(words::UNLISTED)
    }
}

impl std::error::Error for Unlisted {}

/// Фоновая сессия из `claude agents --json`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
pub struct Agent {
    pub id: String,
    /// Процесс; у закрытой сессии его нет.
    pub pid: Option<u32>,
    pub session_id: String,
    pub kind: String,
    pub name: String,
    pub cwd: PathBuf,
    pub status: String,
    pub state: String,
    /// Какой диалог открыт: `permission prompt`, `input needed`…
    pub waiting_for: String,
}

impl Agent {
    pub fn state(&self) -> State {
        match self.state.as_str() {
            // Без диалога это вопрос на словах: ход закончен.
            "blocked" if self.waiting_for.is_empty() => State::Done,
            "blocked" => State::Waiting,
            "working" => State::Working,
            _ if self.status == "busy" => State::Working,
            _ => State::Done,
        }
    }

    /// Задача сессии: имя начинается с её ID.
    pub fn issue(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or_default()
    }

    /// Сессия названа заголовком этой задачи: по нему её узнают после `bd rename`.
    pub fn titled(&self, is: &Issue) -> bool {
        let title = self.name.split_once(' ').map_or("", |(_, t)| t);
        !title.is_empty() && title == session_name("", &is.title)
    }
}

impl Claude {
    /// Команда запуска сессии задачи; без `model` — модель аккаунта, без `effort` — её уровень усилия,
    /// без `advisor` — без советника.
    pub fn launch_cmd(
        &self,
        is: &Issue,
        prompt: &str,
        rule: &str,
        model: Option<&str>,
        effort: Option<&str>,
        advisor: Option<&str>,
    ) -> Result<Cmd> {
        check_text(prompt)?;
        let mut args: Vec<String> = vec!["--bg".into(), "-n".into(), session_name(&is.id, &is.title)];
        args.extend(["--append-system-prompt".into(), rule.to_owned()]);
        // У каждой сессии были бы свои процессы MCP-серверов человека и их описания в контексте.
        args.push("--strict-mcp-config".into());
        // Только серверы проекта: без `--strict-mcp-config` пришли бы и все личные.
        let servers = self.project.join(".mcp.json");
        if self.session.mcp && servers.is_file() {
            args.extend(["--mcp-config".into(), servers.display().to_string()]);
        }
        let tools = light::tools(&self.account_dir(), &self.project, prompt, &self.session.keep_plugins);
        args.extend(["--no-chrome".into(), tools.into()]);
        // Окружения запуска сессии мало: его ей заменяет служба Claude Code своим. Лишнее
        // перекрываем пустым — убрать переменную настройки не умеют.
        let added = environ::added(&self.project);
        let mut env: BTreeMap<String, String> =
            environ::withheld(&added).into_iter().map(|name| (name, String::new())).collect();
        env.insert(NO_MEMORY.0.into(), NO_MEMORY.1.into());
        // Без этого `bd` в рабочей копии поднимает там свой пустой сервер базы.
        env.insert(BEADS_DIR.into(), self.project.join(".beads").display().to_string());
        if light::own_skill(prompt).is_some() {
            env.extend([light::NO_GIT_RULES, light::LONGEST_COMMAND].map(|(name, value)| (name.into(), value.into())));
        }
        if !self.session.security_stop {
            env.insert(light::NO_STOP_REVIEW.0.into(), light::NO_STOP_REVIEW.1.into());
        }
        if effort.is_some() && std::env::var_os(EFFORT_VAR).is_some() {
            env.insert(EFFORT_VAR.into(), String::new());
        }
        let program = std::env::current_exe().context("не найти саму программу")?;
        let stop = self.marks.as_deref().map(|board| stop::command(&program, board));
        let shorten = self.session.long_output.map(|limit| output::command(&program, limit));
        let checks = accept::root(&self.home);
        let hooks = light::Hooks { stop: stop.as_deref(), shorten: shorten.as_deref() };
        let settings = light::settings(self, prompt, &checks, &env, hooks)?;
        args.extend(["--settings".into(), settings]);
        args.extend(["--autocompact".into(), self.session.compact.clone()]);
        if let Some(model) = model {
            check_text(model)?;
            args.extend(["--model".into(), model.to_owned()]);
        }
        if let Some(effort) = effort {
            check_text(effort)?;
            args.extend(["--effort".into(), effort.to_owned()]);
        }
        if let Some(advisor) = advisor {
            check_text(advisor)?;
            args.extend(["--advisor".into(), advisor.to_owned()]);
        }
        args.push(prompt.to_owned());
        let mut cmd = Cmd { only: Some(added), ..self.cmd(args) };
        // Переменная окружения сильнее флага: без этого уровень человека перебил бы выбранный.
        if effort.is_some() {
            cmd.env.push((EFFORT_VAR.into(), None));
        }
        Ok(cmd)
    }

    /// Запускает сессию и возвращает её id.
    pub fn launch(
        &self,
        is: &Issue,
        prompt: &str,
        rule: &str,
        model: Option<&str>,
        effort: Option<&str>,
        advisor: Option<&str>,
    ) -> Result<String> {
        let mut cmd = self.launch_cmd(is, prompt, rule, model, effort, advisor)?;
        self.hand_over_added(&mut cmd)?;
        let out = proc::run(&cmd)?;
        named(&out)
    }

    /// Значения имён из `.bdvr/env` — в настройки сессии: окружение запуска до неё не доходит, а у
    /// службы Claude Code этих переменных может не быть. Настройки тогда идут файлом: аргументы
    /// видны в `ps`. Файл назван по содержимому и остаётся: `--resume` читает его снова.
    fn hand_over_added(&self, cmd: &mut Cmd) -> Result<()> {
        let names = cmd.only.iter().flatten();
        let values: Vec<(String, String)> =
            names.filter_map(|name| std::env::var(name).ok().map(|value| (name.clone(), value))).collect();
        let at = cmd.args.iter().position(|a| a == "--settings");
        let Some(arg) = at.and_then(|at| cmd.args.get_mut(at + 1)).filter(|_| !values.is_empty()) else {
            return Ok(());
        };
        let mut settings: Value = serde_json::from_str(arg)?;
        let env = settings.as_object_mut().context("настройки сессии — не объект")?;
        let env = env.entry("env").or_insert_with(|| Value::Object(Default::default()));
        let env = env.as_object_mut().context("env настроек — не объект")?;
        for (name, value) in values {
            // Пустое, которым очередь уже перекрыла переменную, сильнее.
            env.entry(name).or_insert(Value::String(value));
        }
        let text = settings.to_string();
        let dir = self.account_dir().join("bdvr-env");
        let file = dir.join(format!("{:x}.json", Sha256::digest(text.as_bytes())));
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let mut out = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&file)?;
        out.write_all(text.as_bytes()).with_context(|| format!("не записать {}", file.display()))?;
        *arg = file.display().to_string();
        Ok(())
    }

    /// Чем Claude Code отвечает на `--advisor model`, если не принимает его. По запуску этого не
    /// узнать: `--bg` отвечает `backgrounded` на любой флаг, а сессия падает уже внутри [замер
    /// 21.12.2026, 2.1.353]. Без промпта `-p` отказывает сразу и к модели не обращается.
    pub fn refuses_advisor(&self, model: &str) -> Result<Option<String>> {
        check_text(model)?;
        let done = proc::output(&self.cmd(vec!["-p".into(), "--advisor".into(), model.to_owned()]))?;
        let said = done.out.lines().chain(done.err.lines());
        let refusal = |l: &&str| {
            l.contains("unknown option") && l.contains("--advisor") || l.contains("cannot be used as an advisor")
        };
        Ok(said.into_iter().find(refusal).map(|l| l.trim().to_owned()))
    }

    /// Останавливает сессию; переписка остаётся. Её уже нет — не ошибка.
    ///
    /// Из списка сессия уходит раньше, чем заканчивается её процесс, а пока он жив, Claude Code
    /// считает её занятой [замер 20.12.2026: до секунды с лишним].
    pub fn stop(&self, session: &str) -> Result<()> {
        let own = self.of(session);
        let listed = own.agents().unwrap_or_default();
        let pid = listed.iter().find(|a| a.id == session).and_then(|a| a.pid);
        let stopped = proc::run(&own.cmd(vec!["stop".into(), session.to_owned()]));
        let since = Instant::now();
        while since.elapsed() < STOP_TIME {
            // Недоступный сейчас список мог стать доступным к следующему опросу.
            let gone = !pid.is_some_and(proc::alive)
                && match own.agents() {
                    Ok(all) => !all.iter().any(|a| a.id == session),
                    Err(e) if e.is::<Unlisted>() && since.elapsed() + Duration::from_secs(1) < STOP_TIME => false,
                    Err(e) => return Err(e),
                };
            if gone {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        stopped?;
        bail!("сессия {session} не остановилась")
    }

    /// Убирает законченную сессию из списка; переписка остаётся. Ключей, которые удаляют рабочую
    /// копию вопреки отказу, здесь нет нарочно.
    pub fn rm(&self, session: &str) -> Result<()> {
        proc::run(&self.of(session).cmd(vec!["rm".into(), session.to_owned()]))?;
        Ok(())
    }

    /// Продолжает сессию словами `text`, сначала остановив: живую Claude Code не продолжил
    /// бы, а скопировал. Флагов здесь нет: без них Claude Code
    /// будит её саму со всеми настройками и кешем, а с любым флагом заводит копию.
    ///
    /// Копия идёт без наших настроек, на модели аккаунта и мимо кеша: в ai-getaway-213.1.8 она
    /// стоила $2,10 при $1,49 за всю работу до неё. Поэтому её не ведём, а закрываем.
    pub fn wake(&self, session: &str, text: &str) -> Result<String> {
        check_text(text)?;
        let own = self.of(session);
        own.stop(session)?;
        // Полный id: по короткому продолжается копия.
        let full = own.full_id(session).with_context(|| format!("нет журнала сессии {session}"))?;
        for _ in 0..WAKE_TRIES {
            let args = vec!["--bg".into(), "--resume".into(), full.clone(), text.to_owned()];
            let out = proc::run(&own.cmd(args))?;
            let woken = named(&out)?;
            if woken == session {
                return Ok(woken);
            }
            own.stop(&woken)?;
        }
        bail!("вместо сессии {session} Claude Code продолжает её копию")
    }

    /// Фоновые сессии во всех проектах: своего аккаунта и тех, где ещё идут сессии прежних очередей.
    pub fn agents(&self) -> Result<Vec<Agent>> {
        Ok(self.all_agents()?.into_iter().filter(|a| a.kind == "background").collect())
    }

    /// Вместе с законченными: их процесс вышел, и без `--all` Claude Code их не называет
    /// [замер 23.12.2026: 4 фоновых без процесса в обычном списке и 157 с `--all`].
    /// Вместе с открытыми человеком.
    pub fn listed(&self) -> Result<Vec<Agent>> {
        self.listing(&["--all"])
    }

    /// Вместе с сессиями, открытыми человеком в терминале.
    pub fn all_agents(&self) -> Result<Vec<Agent>> {
        self.listing(&[])
    }

    fn listing(&self, more: &[&str]) -> Result<Vec<Agent>> {
        let mut all = self.listing_here(more)?;
        // Закрытых на другом аккаунте ищут, только когда спросили и о законченных.
        let away = self.away.iter().filter(|a| a.open || !more.is_empty()).map(|a| &a.account);
        for account in away.collect::<BTreeSet<_>>().into_iter().filter(|dir| dir.is_dir()) {
            let there = self.on(account).listing_here(more);
            all.extend(there.with_context(|| words::account_unlisted(account))?);
        }
        Ok(all)
    }

    fn listing_here(&self, more: &[&str]) -> Result<Vec<Agent>> {
        let args = ["agents", "--json"].iter().chain(more).map(|a| (*a).to_owned()).collect();
        let out = proc::run(&self.cmd(args))?;
        if out.trim().is_empty() {
            return Err(Unlisted.into());
        }
        // Запись `null` или без полей — не наша сессия: у той есть хотя бы вид и ID.
        let all: Option<Vec<Option<Agent>>> = serde_json::from_str(&out).context("claude agents: непонятный ответ")?;
        Ok(all.ok_or(Unlisted)?.into_iter().flatten().filter(|a| !a.kind.is_empty()).collect())
    }

    /// Лимиты подписки. Это команда самой программы: до модели она не доходит.
    pub fn limits(&self, now: Timestamp, stop: &AtomicBool) -> Result<Limits> {
        // Настройки проекта не берём: они могут запускать программы, а лимиты — дело аккаунта.
        let asked = Cmd { timeout: LIMITS_TIME, ..self.quick(&["/usage", "--setting-sources", "user"]) };
        pace::parse(&proc::run_unless(&asked, stop)?, now)
    }

    /// Делает задачу одной сессией и ждёт её конца. Флаги те же, что у сессии очереди, но без службы:
    /// `-p` сам называет расход, а потолок держит `--max-budget-usd`.
    pub fn attempt(&self, t: &Trial) -> Result<Tried> {
        let mut cmd = self.launch_cmd(t.is, t.prompt, t.rule, Some(t.model), Some(t.effort), None)?;
        // Первые три — `--bg -n имя`.
        let cap = t.cap.to_string();
        let head = ["-p", "--output-format", "json", "--no-session-persistence", "--max-budget-usd", &cap];
        cmd.args.splice(..3, head.map(String::from));
        let at = cmd.args.iter().position(|a| a == "--settings").context("нет настроек сессии")? + 1;
        let mut settings: Value = serde_json::from_str(&cmd.args[at])?;
        let deny = settings["permissions"]["deny"].as_array_mut().context("в настройках сессии нет запретов")?;
        let set = t.closed.display();
        for rule in ["Bash(bd *)".into(), "Bash(bdvr *)".into(), format!("Read(/{set}/**)"), format!("Edit(/{set}/**)")]
        {
            deny.push(Value::String(rule));
        }
        // Настройки сильнее окружения запуска: без замены пробная сессия увидела бы настоящую базу.
        settings["env"][BEADS_DIR] = Value::String(t.beads.display().to_string());
        cmd.args[at] = settings.to_string();
        self.hand_over_added(&mut cmd)?;
        cmd.env.push((BEADS_DIR.into(), Some(t.beads.into())));
        cmd.timeout = TRY_TIME;
        let a = Answer::parse(&proc::output(&cmd)?)?;
        // Дошла до потолка — это результат: столько стоит и не сделана. Остальное — не о задаче.
        if a.is_error && a.subtype != "error_max_budget_usd" {
            let why = a.result.filter(|r| !r.trim().is_empty()).or(a.errors.into_iter().next());
            bail!("сессия оборвалась: {}", why.unwrap_or(a.subtype));
        }
        Ok(Tried { spend: a.spend(t.model), requests: a.num_turns })
    }

    /// Сколько токенов в начале сессии очереди: один запрос короткой сессии с теми же флагами.
    /// Второе — его цена в долларах.
    ///
    /// Инструмент, который модель успеет позвать, не выполнится: его отклоняет хук, а на начало
    /// контекста хук не влияет [замер 24.12.2026, 2.1.357: с `--max-turns 1` расход — один запрос].
    pub fn start_size(&self, model: &str, without: Option<Without>) -> Result<(u64, f64)> {
        let is = Issue { id: "measure".into(), title: "замер старта".into(), ..Issue::default() };
        let rule = rules::session(
            &self.project,
            Some("measure-integration"),
            crate::settings::CAP,
            self.session.tests_later,
            crate::tasks::speaking(),
        );
        let prompt = "/bdvr-implement measure: это замер старта, ничего не делай и ответь OK";
        let mut cmd = self.launch_cmd(&is, prompt, &rule, Some(model), Some("low"), None)?;
        let head = ["-p", "--output-format", "json", "--no-session-persistence", "--max-budget-usd", "1"];
        cmd.args.splice(..3, head.into_iter().chain(["--max-turns", "1"]).map(String::from));
        let at = cmd.args.iter().position(|a| a == "--settings").context("нет настроек сессии")? + 1;
        let mut settings: Value = serde_json::from_str(&cmd.args[at])?;
        settings["hooks"]["PreToolUse"] = serde_json::json!([{"hooks": [{"type": "command", "command": "exit 2"}]}]);
        if without == Some(Without::Memory) {
            settings["env"][NO_CLAUDE_MD] = "1".into();
            cmd.env.push((NO_CLAUDE_MD.into(), Some("1".into())));
        }
        cmd.args[at] = settings.to_string();
        match without {
            Some(Without::Rule) => {
                if let Some(at) = cmd.args.iter().position(|a| a == "--append-system-prompt") {
                    cmd.args.drain(at..at + 2);
                }
            }
            Some(Without::Files) => {
                for tools in cmd.args.iter_mut().filter(|a| a.starts_with("--tools=")) {
                    *tools = tools.replace(",Read,Edit,Write", "");
                }
            }
            Some(Without::Memory) | None => {}
        }
        self.hand_over_added(&mut cmd)?;
        cmd.timeout = ASK_TIME;
        let a = Answer::parse(&proc::output(&cmd)?)?;
        // Оба отказа — после первого запроса: его расход уже посчитан.
        let stopped = ["error_max_turns", "error_max_budget_usd"].contains(&a.subtype.as_str());
        let tokens = a.usage.input_tokens + a.usage.cache_creation_input_tokens + a.usage.cache_read_input_tokens;
        if tokens == 0 || a.is_error && !stopped {
            let why = a.result.filter(|r| !r.trim().is_empty()).or(a.errors.into_iter().next());
            bail!("замер не удался: {}", why.unwrap_or(a.subtype));
        }
        Ok((tokens, a.total_cost_usd))
    }

    /// Спрашивает модель о проекте, давая только читать.
    pub fn ask(&self, q: &Question) -> Result<Reply> {
        self.ask_seeing(q, None)
    }

    /// То же, но вопрос можно прервать флагом `stop`: тогда ошибка.
    pub fn ask_unless(&self, q: &Question, stop: &AtomicBool) -> Result<Reply> {
        self.asked(q, None, stop)
    }

    /// То же, но читать можно и папку `beside` вне проекта.
    pub fn ask_seeing(&self, q: &Question, beside: Option<&Path>) -> Result<Reply> {
        self.asked(q, beside, &AtomicBool::new(false))
    }

    fn asked(&self, q: &Question, beside: Option<&Path>, stop: &AtomicBool) -> Result<Reply> {
        let mut cmd = self.quick(&["--effort", q.effort, "--tools", "Read,Grep,Glob", "--json-schema", q.schema]);
        cmd.timeout = ASK_TIME;
        if q.model != rate::ACCOUNT {
            cmd.args.extend(["--model".to_owned(), q.model.to_owned()]);
        }
        if let Some(dir) = beside {
            cmd.args.extend(["--add-dir".to_owned(), dir.display().to_string()]);
        }
        if let Some((copy, budget)) = q.stranger {
            // Настройки копии мог поменять агент, а они запускают программы: берём только личные.
            cmd.args.extend(["--setting-sources", "user", "--max-budget-usd", budget].map(String::from));
            cmd.dir = copy.to_owned();
            cmd.timeout = READ_TIME;
        }
        let done = proc::fed_unless(&cmd, Some(q.prompt.clone()), stop)?;
        let a = Answer::parse(&done)?;
        let spend = a.spend(q.model);
        // 408 и 429 проходят сами, как и все 5xx.
        let lasting = a.api_error_status.is_some_and(|s| (400..500).contains(&s) && s != 408 && s != 429);
        let refusal = || a.result.filter(|r| !r.trim().is_empty()).or(a.errors.into_iter().next());
        let answer = a.structured_output.ok_or_else(|| refusal().unwrap_or_else(|| "ответа нет".into()));
        Ok(Reply { answer, spend, lasting })
    }

    /// Короткий запрос без следов: ни сессии в списке, ни журнала, ни хуков.
    fn quick(&self, args: &[&str]) -> Cmd {
        let mut all = vec!["-p"];
        all.extend(args);
        all.extend(["--output-format", "json", "--no-session-persistence", "--strict-mcp-config"]);
        // Час кеша дороже, а запрос живёт минуты.
        all.extend(["--settings", r#"{"disableAllHooks":true,"promptCacheTtl":"5m"}"#]);
        self.cmd(all.into_iter().map(String::from).collect())
    }

    pub fn account_dir(&self) -> PathBuf {
        self.account.clone().unwrap_or_else(|| self.home.join(".claude"))
    }

    /// Этот же `Claude` на аккаунте `dir`.
    fn on(&self, dir: &Path) -> Self {
        Self { account: account_of(Some(dir.to_owned()), &self.home), away: Vec::new(), ..self.clone() }
    }

    /// Этот же `Claude` на аккаунте, где запущена сессия.
    pub fn of(&self, session: &str) -> Self {
        let away = self.away.iter().find(|a| a.session == session);
        away.map_or_else(|| Self { away: Vec::new(), ..self.clone() }, |a| self.on(&a.account))
    }

    /// Дочитывает журналы сессий очереди и отдаёт их по сессиям. `cache` хранит прочитанное: по
    /// сессии — её полный id и журнал; кто читает один раз, передаёт пустой. Отданным журналам сказаны
    /// отметки хука `Stop` из папки доски `board`.
    pub fn journals(
        &self,
        board: &Path,
        queue: Option<&Queue>,
        cache: &mut HashMap<String, (String, Journal)>,
    ) -> HashMap<String, Journal> {
        let sessions: Vec<&String> = queue
            .into_iter()
            .flat_map(|q| {
                let jobs = q.jobs.iter().filter_map(|j| j.session.as_ref());
                jobs.chain(q.parked.iter().filter_map(|p| p.session.as_ref()))
            })
            .collect();
        cache.retain(|id, _| sessions.contains(&id));
        for id in sessions {
            if !cache.contains_key(id)
                && let Some(full) = self.full_id(id)
            {
                cache.insert(id.clone(), (full, Journal::default()));
            }
            if let Some((full, journal)) = cache.get_mut(id) {
                journal.poll(&self.of(id).account_dir(), full);
            }
        }
        let stopped = |(id, (full, journal)): (&String, &(String, Journal))| {
            let mut journal = journal.clone();
            journal.stopped(stop::read(board, full).as_ref());
            (id.clone(), journal)
        };
        cache.iter().map(stopped).collect()
    }

    /// Полный id сессии по началу: так называется её журнал.
    pub fn full_id(&self, session: &str) -> Option<String> {
        let projects = std::fs::read_dir(self.of(session).account_dir().join("projects")).ok()?;
        projects.flatten().filter_map(|p| std::fs::read_dir(p.path()).ok()).flatten().flatten().find_map(|f| {
            let name = f.file_name().into_string().ok()?;
            Some(name.strip_suffix(".jsonl")?.to_owned()).filter(|id| id.starts_with(session))
        })
    }

    /// Открывает сессию в этом терминале.
    pub fn attach(&self, session: &str) -> std::process::Command {
        self.attached(session).command()
    }

    /// Та же команда для своего окошка (`pane`).
    pub fn attached(&self, session: &str) -> Cmd {
        self.of(session).cmd(vec!["attach".into(), session.to_owned()])
    }

    fn cmd(&self, args: Vec<String>) -> Cmd {
        Cmd {
            program: "claude".into(),
            args,
            only: Some(environ::known(&self.project)),
            // Основному аккаунту переменная мешает: с ней Claude Code ищет настройки не там.
            env: [(ACCOUNT_VAR.into(), self.account.as_ref().map(Into::into))]
                .into_iter()
                .chain(SWAPS.iter().map(|var| ((*var).to_owned(), None)))
                .chain([(NO_MEMORY.0.to_owned(), Some(NO_MEMORY.1.into()))])
                .collect(),
            dir: self.project.clone(),
            timeout: Duration::from_secs(120),
        }
    }
}

/// Имя сессии: ID задачи и начало её заголовка, одной строкой.
fn session_name(issue: &str, title: &str) -> String {
    let title = title
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let short: String = title.chars().take(TITLE).collect();
    format!("{issue} {short}").trim().to_owned()
}

/// Текст, который можно передать аргументом: не флаг и без управляющих символов, кроме конца строки.
fn check_text(text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty() && !text.starts_with('-') && !text.contains(|c: char| c.is_control() && c != '\n'),
        "недопустимый текст: {text:?}"
    );
    Ok(())
}

/// Id из строки «backgrounded · d85dcc7a · имя».
/// Сессия, которую назвал `claude --bg`; без имени неизвестно, работает ли она.
fn named(out: &str) -> Result<String> {
    session_id(out).with_context(|| format!("claude не назвал сессию: {}", proc::first_line(out).unwrap_or("пусто")))
}

fn session_id(out: &str) -> Option<String> {
    let out = strip_ansi(out);
    let rest = out.split_once("backgrounded")?.1.trim_start().strip_prefix('·')?;
    let id: String = rest.trim_start().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    (!id.is_empty()).then_some(id)
}

/// Убирает цвета терминала: ESC [ … буква.
pub(crate) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            chars.by_ref().find(char::is_ascii_alphabetic);
        } else {
            out.push(c);
        }
    }
    out
}

/// Папка аккаунта по переменной окружения; основная — `None`.
pub fn account_from_env(home: &Path) -> Option<PathBuf> {
    account_of(None, home)
}

/// Аккаунт очереди: записанный при запуске сильнее переменной окружения. Основной — `None`.
pub fn account_of(recorded: Option<PathBuf>, home: &Path) -> Option<PathBuf> {
    recorded.or_else(|| std::env::var_os(ACCOUNT_VAR).map(PathBuf::from)).filter(|d| d != &home.join(".claude"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_session_id() {
        let out = "Starting background service…\n\u{1b}[2mbackgrounded\u{1b}[0m · d85dcc7a · shop-1 Оплата\n  claude agents\n";
        assert_eq!(session_id(out).as_deref(), Some("d85dcc7a"));
        assert_eq!(session_id("started\n"), None);
    }

    #[test]
    fn name_is_one_short_line() {
        assert_eq!(session_name("shop-1", "Оплата\n\u{1b}картой"), "shop-1 Оплата картой");
        assert_eq!(session_name("shop-1", &"я".repeat(80)).chars().count(), 7 + TITLE);
    }

    #[test]
    fn a_command_of_our_session_ends_before_the_cache_expires() {
        let claude = Claude {
            account: Some("/nowhere/account".into()),
            home: "/nowhere".into(),
            project: "/nowhere/project".into(),
            in_place: false,
            marks: None,
            session: Session::default(),
            away: Vec::new(),
        };
        let is = Issue { id: "shop-1".into(), title: "Оплата".into(), ..Issue::default() };
        let longest = |prompt: &str| {
            let cmd = claude.launch_cmd(&is, prompt, "rule", None, None, None).unwrap();
            let at = cmd.args.iter().position(|a| a == "--settings").unwrap();
            let settings: Value = serde_json::from_str(&cmd.args[at + 1]).unwrap();
            settings["env"]["BASH_MAX_TIMEOUT_MS"].clone()
        };
        assert_eq!(longest("/bdvr-implement shop-1"), "250000");
        // В сессии очереди переменная уже стоит, и чужой команде её перекрывают пустой.
        assert_ne!(longest("/nobody shop-1"), "250000", "чужая команда может ждать дольше");
    }

    #[test]
    fn session_settings_reach_the_launch_flags() {
        let dir = tempfile::tempdir().unwrap();
        let (account, project) = (dir.path().join("account"), dir.path().join("project"));
        fs::create_dir_all(&account).unwrap();
        fs::create_dir_all(&project).unwrap();
        // Без своего скилла команда чужая, и плагины не трогаются.
        fs::create_dir_all(account.join("skills/bdvr-implement")).unwrap();
        fs::write(account.join("skills/bdvr-implement/SKILL.md"), "x").unwrap();
        fs::write(account.join("settings.json"), r#"{"enabledPlugins":{"figma@m":true,"other@m":true}}"#).unwrap();
        let mut claude = Claude {
            account: Some(account),
            home: dir.path().into(),
            project: project.clone(),
            in_place: false,
            marks: None,
            session: Session::default(),
            away: Vec::new(),
        };
        let is = Issue { id: "shop-1".into(), title: "Оплата".into(), ..Issue::default() };
        let launch = |claude: &Claude| {
            let args = claude.launch_cmd(&is, "/bdvr-implement shop-1", "rule", None, None, None).unwrap().args;
            let after = |flag: &str| args.iter().position(|a| a == flag).map(|at| args[at + 1].clone());
            let settings: Value = serde_json::from_str(&after("--settings").unwrap()).unwrap();
            (after("--autocompact"), after("--mcp-config"), args.clone(), settings["enabledPlugins"].clone())
        };
        let (compact, mcp, args, plugins) = launch(&claude);
        assert_eq!((compact.as_deref(), mcp), (Some("200000"), None));
        assert!(args.iter().any(|a| a == "--tools=Bash,Read,Edit,Write"));
        assert_eq!(plugins["figma@m"], false);
        let unchecked = |args: &[String]| args.iter().any(|a| a.contains(r#""ENABLE_STOP_REVIEW":"0""#));
        assert!(!unchecked(&args), "проверку безопасности убирает только настройка");
        claude.session.security_stop = false;
        assert!(unchecked(&launch(&claude).2));

        claude.session =
            Session { compact: "auto".into(), mcp: true, keep_plugins: vec!["figma".into()], ..claude.session };
        assert_eq!(launch(&claude).1, None, "без .mcp.json подключать нечего");
        fs::write(project.join(".mcp.json"), "{}").unwrap();
        let (compact, mcp, args, plugins) = launch(&claude);
        assert_eq!(compact.as_deref(), Some("auto"));
        assert_eq!(mcp, Some(project.join(".mcp.json").display().to_string()));
        assert!(args.iter().any(|a| a == "--strict-mcp-config"), "чужие серверы человека не берутся");
        assert!(args.iter().any(|a| a == "--tools=Bash,Read,Edit,Write,Skill"), "скиллы плагина надо чем вызвать");
        assert!(plugins.get("figma@m").is_none() && plugins["other@m"] == false, "{plugins}");

        let hook = |args: &[String]| args.iter().any(|a| a.contains("PostToolUse") && a.contains("hook output 10000"));
        assert!(!hook(&args), "сама собой длинные ответы никто не трогает");
        claude.session.long_output = Some(10_000);
        assert!(hook(&launch(&claude).2));
    }

    #[test]
    fn a_session_is_reached_on_the_account_it_was_started_on() {
        let away = |session: &str, dir: &str| Away { session: session.into(), account: dir.into(), open: true };
        let claude = Claude {
            account: Some("/h/work".into()),
            home: "/h".into(),
            project: "/p".into(),
            in_place: false,
            marks: None,
            session: Session::default(),
            away: vec![away("s1", "/h/.claude"), away("s2", "/h/spare")],
        };
        let variable = |session: &str| {
            let cmd = claude.of(session).cmd(vec![]);
            cmd.env.into_iter().find(|(name, _)| name == ACCOUNT_VAR).and_then(|(_, dir)| dir)
        };
        assert_eq!(variable("s1"), None, "основному аккаунту переменная мешает");
        assert_eq!(variable("s2"), Some("/h/spare".into()));
        assert_eq!(variable("new"), Some("/h/work".into()));
    }

    #[test]
    fn refuses_flags_and_control_characters() {
        for bad in ["", "  ", "--bare", "a\tb", "a\u{1b}b"] {
            assert!(check_text(bad).is_err(), "{bad:?}");
        }
        assert!(check_text("/bdv-implement shop-1\nи ещё").is_ok());
    }
}
