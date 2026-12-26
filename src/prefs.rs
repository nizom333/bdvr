//! Вкладка «Настройки»: что выбрано, клавиши и отрисовка. Разделы, строки и варианты берутся из
//! таблицы `settings`; файл пишет тот, кто исполняет просьбу `Action::Set`.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use crate::page;
use crate::screen::{Action, Shot, cut, frame};
use crate::settings::{self, Entry, Kind, Layer, Origin, TABLE, Value};
use crate::theme::{self, WARN, WORK};
use crate::{config, import, setup, tasks, words};

/// Что выбрано на вкладке.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    /// Номер настройки в таблице.
    at: usize,
    /// Правка идёт в файл проекта, иначе — в файл человека.
    shared: bool,
    mode: Mode,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Browse,
    /// Раскрыт список вариантов: на каком курсор. За последним — «своё имя», где оно бывает.
    Pick(usize),
    Type(String),
    /// Ждёт новую клавишу действия.
    Capture,
    /// Ждёт `y`: правка ослабляет проверки.
    Confirm(Option<Value>),
}

impl Prefs {
    /// Набирают: `Tab` и вставка достаются полю.
    pub(crate) fn typing(&mut self) -> Option<&mut String> {
        match &mut self.mode {
            Mode::Type(text) => Some(text),
            _ => None,
        }
    }

    /// Ждут клавишу: `Tab` — тоже нажатие, а не переход.
    pub(crate) fn capturing(&self) -> bool {
        self.mode == Mode::Capture
    }

    /// Ушли с вкладки: начатое бросается.
    pub(crate) fn leave(&mut self) {
        self.mode = Mode::Browse;
    }

    fn entry(&self) -> &'static Entry {
        &TABLE[self.at.min(TABLE.len() - 1)]
    }

    /// Личное пишется только в файл человека, что бы ни выбрали клавишей `P`. Об аккаунте экран говорит
    /// отказом: молча сменить его во всех проектах — не то, о чём просили.
    fn shared(&self) -> bool {
        self.shared && (!self.entry().personal() || self.entry().kind == Kind::Account)
    }

    fn origin(&self) -> Origin {
        if self.shared() { Origin::Project } else { Origin::Person }
    }

    pub(crate) fn press(&mut self, key: KeyCode, shot: &Shot, flash: &mut Option<String>) -> Option<Action> {
        *flash = None;
        let entry = self.entry();
        match std::mem::take(&mut self.mode) {
            Mode::Browse => return self.browse(key, shot, flash),
            Mode::Pick(at) => {
                let options = entry.options();
                let last = options.len() - usize::from(!entry.free());
                match key {
                    KeyCode::Up | KeyCode::Char('k' | 'л') => self.mode = Mode::Pick(at.saturating_sub(1)),
                    KeyCode::Down | KeyCode::Char('j' | 'о') => self.mode = Mode::Pick((at + 1).min(last)),
                    KeyCode::Enter => match options.get(at) {
                        Some(word) => return self.propose(Some(Value::Text((*word).into())), shot, flash),
                        None => self.mode = Mode::Type(current(entry, shot)),
                    },
                    KeyCode::Esc => {}
                    _ => self.mode = Mode::Pick(at),
                }
            }
            Mode::Type(mut text) => match key {
                KeyCode::Enter => match entry.parse(text.trim()) {
                    Ok(value) => return self.propose(Some(value), shot, flash),
                    Err(why) => {
                        *flash = Some(why);
                        self.mode = Mode::Type(text);
                    }
                },
                KeyCode::Esc => {}
                _ => {
                    match key {
                        KeyCode::Backspace => drop(text.pop()),
                        KeyCode::Char(c) => text.push(c),
                        _ => {}
                    }
                    self.mode = Mode::Type(text);
                }
            },
            Mode::Capture => {
                let typed = match key {
                    KeyCode::Esc => return None,
                    KeyCode::Char(c) => entry.parse(&c.to_string()),
                    _ => Err(words::SERVICE_KEY.into()),
                };
                match typed {
                    Ok(value) => return self.propose(Some(value), shot, flash),
                    Err(why) => *flash = Some(why),
                }
            }
            Mode::Confirm(value) => {
                if matches!(key, KeyCode::Char('y' | 'н')) {
                    return Some(self.set(value));
                }
                *flash = Some(words::NOT_CHANGED.into());
            }
        }
        None
    }

    fn browse(&mut self, key: KeyCode, shot: &Shot, flash: &mut Option<String>) -> Option<Action> {
        let entry = self.entry();
        match key {
            KeyCode::Char('q' | 'й') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Up | KeyCode::Char('k' | 'л') => self.at = self.at.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j' | 'о') => self.at = (self.at + 1).min(TABLE.len() - 1),
            KeyCode::Char('P' | 'p' | 'З' | 'з') => self.shared = !self.shared,
            KeyCode::Char('u' | 'г') => {
                if settings::named(&shot.files, self.origin(), entry) {
                    return self.propose(None, shot, flash);
                }
                *flash = Some(words::nothing_to_reset(self.origin()));
            }
            KeyCode::Enter if entry.kind == Kind::Key => self.mode = Mode::Capture,
            KeyCode::Enter if entry.kind == Kind::Bool => {
                // Обратное тому, что в выбранном файле; незаданное там — тому, что действует.
                let written = settings::written(&shot.files, self.origin(), entry);
                let on = written.unwrap_or_else(|| settings::resolve(entry, &shot.files).0).on();
                return self.propose(Some(Value::Bool(!on)), shot, flash);
            }
            KeyCode::Enter => {
                let options = entry.options();
                if options.is_empty() {
                    self.mode = Mode::Type(current(entry, shot));
                } else {
                    let now = current(entry, shot);
                    let own = if entry.free() { options.len() } else { 0 };
                    self.mode = Mode::Pick(options.iter().position(|word| *word == now).unwrap_or(own));
                }
            }
            _ => {}
        }
        None
    }

    fn propose(&mut self, value: Option<Value>, shot: &Shot, flash: &mut Option<String>) -> Option<Action> {
        if let Some(why) = settings::refusal(&shot.files, self.entry(), value.as_ref(), self.shared()) {
            *flash = Some(why);
            return None;
        }
        if settings::weakens(&shot.files, self.origin(), self.entry(), value.clone()) {
            *flash = Some(words::weakens(self.origin()));
            self.mode = Mode::Confirm(value);
            return None;
        }
        Some(self.set(value))
    }

    fn set(&self, value: Option<Value>) -> Action {
        Action::Set { key: self.entry().key, value, shared: self.shared() }
    }
}

/// Значение строкой для поля ввода; незаданное — пустое.
fn current(entry: &Entry, shot: &Shot) -> String {
    match settings::resolve(entry, &shot.files).0 {
        Value::Unset => String::new(),
        value => words::shown(&value),
    }
}

/// Записывает настройку в файл человека или, `shared`, проекта; без `value` — убирает. Одна дорога
/// для `bdvr config`, экрана и окна: отказы у всех те же.
pub fn write(home: &Path, project: &Path, entry: &Entry, value: Option<Value>, shared: bool) -> Result<bool> {
    let (files, _) = config::layers(home, project);
    if let Some(why) = settings::refusal(&files, entry, value.as_ref(), shared) {
        bail!(why);
    }
    let store = entry.key == tasks::KEY;
    if store && let Some(why) = tasks::locked(home, project)? {
        bail!(why);
    }
    let path = if shared { config::project(project)? } else { config::person(home) };
    let changed = config::save(&path, entry, value, !shared)?;
    if store {
        // Подсказки и наша справка в начале сессии называют команды хранилища.
        tasks::speak(tasks::Door::of(home, project)?.kind());
        setup::prime(project).context("короткая справка не записана")?;
    }
    Ok(changed)
}

/// Пишет файл настроек целиком, набранным текстом. Не пусто в ответе — запись ослабит эти проверки
/// и без `sure` не сделана. `was` — что было в файле, когда его читали: чужую правку не затираем.
pub fn rewrite(
    home: &Path,
    project: &Path,
    shared: bool,
    was: Option<&str>,
    now: &str,
    sure: bool,
) -> Result<Vec<&'static str>> {
    let origin = if shared { Origin::Project } else { Origin::Person };
    let (new, skipped) = settings::layer(origin, now);
    if !skipped.is_empty() {
        bail!(skipped.join("; "));
    }
    let (files, _) = config::layers(home, project);
    // Слой проекта старше слоя человека.
    let mut after: Vec<Layer> = files.iter().filter(|l| l.origin() != origin).cloned().collect();
    after.insert(if shared { 0 } else { after.len() }, new.clone());
    for (entry, value) in changed(origin, was, now) {
        if entry.kind == Kind::Account
            && let Some(why) = settings::refusal(&after, entry, value.as_ref(), shared)
        {
            bail!(why);
        }
    }
    let weakened = weakened(home, project, shared, was, now);
    if !sure && !weakened.is_empty() {
        return Ok(weakened);
    }
    // Об ослаблении спрошено выше.
    #[expect(clippy::disallowed_methods)]
    put(home, project, shared, was, now)?;
    Ok(Vec::new())
}

/// Ключи, которые в тексте `now` заданы не так, как в `was`, и новые значения.
fn changed(origin: Origin, was: Option<&str>, now: &str) -> Vec<(&'static settings::Entry, Option<Value>)> {
    let read = |text: &str| settings::layer(origin, text).0;
    let (old, new) = (was.map(read), read(now));
    let value = |layer: &Layer, entry| settings::written(std::slice::from_ref(layer), origin, entry);
    let all = TABLE.iter().map(|entry| (entry, value(&new, entry)));
    all.filter(|(entry, new)| old.as_ref().and_then(|old| value(old, entry)) != *new).collect()
}

/// Какие проверки ослабит замена текста `was` на `now` в этом файле: без согласия человека так не пишут.
pub fn weakened(home: &Path, project: &Path, shared: bool, was: Option<&str>, now: &str) -> Vec<&'static str> {
    let origin = if shared { Origin::Project } else { Origin::Person };
    let (files, _) = config::layers(home, project);
    let weaker = changed(origin, was, now).into_iter();
    weaker
        .filter(|(entry, value)| settings::weakens(&files, origin, entry, value.clone()))
        .map(|(e, _)| e.key)
        .collect()
}

/// Пишет файл настроек как есть, без проверки текста и без вопроса об ослаблении проверок (см. `weakened`):
/// так его возвращают после сброса и отмены.
pub fn put(home: &Path, project: &Path, shared: bool, was: Option<&str>, now: &str) -> Result<()> {
    let origin = if shared { Origin::Project } else { Origin::Person };
    let entry = settings::find(tasks::KEY).map_err(|why| anyhow!(why))?;
    let kept = |text: &str| {
        let layer = settings::layer(origin, text).0;
        settings::written(std::slice::from_ref(&layer), origin, entry)
    };
    let store = was.and_then(kept) != kept(now);
    if store && let Some(why) = tasks::locked(home, project)? {
        bail!(why);
    }
    let path = if shared { config::project(project)? } else { config::person(home) };
    config::change(&path, !shared, |file| match file == was {
        true => Ok(Some(now.to_owned())),
        false => Err(words::CHANGED_MEANWHILE.into()),
    })?;
    if store {
        tasks::speak(tasks::Door::of(home, project)?.kind());
        setup::prime(project).context("короткая справка не записана")?;
    }
    Ok(())
}

/// Ключи и значения, которые убрал сброс.
pub type Lost = Vec<(&'static str, Value)>;

/// Текст файла без всех заданных в нём настроек и что при этом пропало. Аккаунты — не настройка с
/// умолчанием, а смена хранилища задач спрятала бы их: то и другое остаётся.
pub fn reset(was: &str) -> Result<(String, Lost)> {
    let (layer, _) = settings::layer(Origin::Person, was);
    let (mut now, mut lost) = (was.to_owned(), Vec::new());
    settings::sections(was).map_err(|why| anyhow!(why))?;
    for entry in TABLE.iter().filter(|e| e.key != tasks::KEY) {
        let Some(text) = settings::edit(Some(&now), entry, None).map_err(|why| anyhow!(why))? else { continue };
        now = text;
        let value = settings::written(std::slice::from_ref(&layer), Origin::Person, entry);
        lost.push((entry.key, value.unwrap_or(Value::Unset)));
    }
    Ok((now, lost))
}

/// Переносит настройки прежней bdv в файл человека; заданное здесь не трогает. `None` — её файла нет,
/// иначе по строке на каждый ключ: что взято и что пропущено.
pub fn import_bdv(home: &Path) -> Result<Option<Vec<String>>> {
    let from = config::bdv(home);
    let text = match fs::read_to_string(&from) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("не прочитать {}", from.display())),
    };
    let found = import::bdv(&text).map_err(|why| anyhow!("{}: {why}", from.display()))?;
    let path = config::person(home);
    let own = fs::read_to_string(&path).ok().map(|text| settings::layer(Origin::Person, &text).0);
    let mut lines: Vec<String> = found.skipped.iter().map(|(name, why)| words::not_imported(name, why)).collect();
    for import::Taken { from, entry, value } in found.taken {
        let set =
            own.as_ref().is_some_and(|own| settings::resolve(entry, std::slice::from_ref(own)).1 == Origin::Person);
        if set {
            lines.push(words::not_imported(&from, &words::already_set(entry.key)));
        } else {
            let line = words::imported(entry.key, &value, &from);
            config::save(&path, entry, Some(value), true)?;
            lines.push(line);
        }
    }
    Ok(Some(lines))
}

/// Дописывает папку аккаунта в список человека и называет, под каким именем. Внутрь папки не смотрит.
pub fn add_account(home: &Path, project: &Path, dir: &Path) -> Result<String> {
    let all = settings::accounts(&config::layers(home, project).0, home);
    if !dir.is_absolute() || !dir.is_dir() {
        bail!(words::not_account_dir(dir));
    }
    let real = |d: &Path| fs::canonicalize(d).unwrap_or_else(|_| d.to_owned());
    if let Some(had) = all.iter().find(|a| real(&a.dir) == real(dir)) {
        bail!(words::account_listed(&had.name));
    }
    let name = settings::account_name(dir, &all);
    let text = dir.to_str().context(words::not_account_dir(dir))?;
    let short = dir.strip_prefix(home).ok().and_then(Path::to_str).map(|rest| format!("~/{rest}"));
    let dir = short.as_deref().unwrap_or(text);
    config::change(&config::person(home), true, |was| settings::edit_accounts(was, &name, Some(dir)))?;
    Ok(name)
}

/// Убирает аккаунт из списка, а его папку не трогает. Был аккаунтом очереди — выбор убирается вместе
/// с ним: иначе очередь отказалась бы идти.
pub fn remove_account(home: &Path, project: &Path, name: &str) -> Result<()> {
    let entry = settings::find(QUEUE_ACCOUNT).map_err(|why| anyhow!(why))?;
    let (layers, _) = config::layers(home, project);
    let chosen = settings::written(&layers, Origin::Person, entry).is_some_and(|v| v.text() == Some(name));
    let person = config::person(home);
    config::change(&person, true, |was| settings::edit_accounts(was, name, None))?;
    if chosen {
        config::save(&person, entry, None, true)?;
    }
    Ok(())
}

const QUEUE_ACCOUNT: &str = "queue.account";

/// Что сказать после записи: записано, а если здесь действует другое — почему.
pub fn saved(entry: &Entry, value: Option<&Value>, shared: bool, files: &[Layer]) -> String {
    let (now, origin) = settings::resolve(entry, files);
    let to = if shared { Origin::Project } else { Origin::Person };
    match value {
        None => words::reset(to, &now, origin),
        Some(value) if *value == now => words::saved(to),
        Some(_) => words::saved_but(to, &now, origin, entry.only_stronger && shared),
    }
}

pub(crate) fn draw(f: &mut Frame, [main, news, keys]: [Rect; 3], shot: &Shot, prefs: &Prefs, flash: Option<&str>) {
    let side = (main.width * 3 / 5).min(84);
    let [side, body] = Layout::horizontal([Constraint::Length(side), Constraint::Fill(1)]).areas(main);
    draw_list(f, side, shot, prefs);
    draw_help(f, body, shot, prefs);

    let entry = prefs.entry();
    let text = flash.map(str::to_owned).or_else(|| shot.skipped.first().cloned());
    let text = cut(&text.unwrap_or_default(), usize::from(news.width).saturating_sub(2));
    f.render_widget(Line::from(format!(" {text}")).fg(WARN), news);
    let to = format!("P пишу: {}", words::origin(prefs.origin()));
    let hints = match &prefs.mode {
        Mode::Browse => {
            format!("Tab очередь · ↑↓ выбор · Enter изменить · u умолчание · {to} · q выход")
        }
        Mode::Pick(_) => format!("↑↓ вариант · Enter выбрать · Esc отмена · пишу: {}", words::origin(prefs.origin())),
        Mode::Type(typed) => {
            let room = usize::from(keys.width).saturating_sub(40);
            let tail: String = typed.chars().skip(typed.chars().count().saturating_sub(room)).collect();
            let line = vec![
                " › ".fg(WARN),
                tail.into(),
                "▏".fg(WARN),
                format!("  {} · Enter — записать, Esc — отмена", words::setting_title(entry.key)).dim(),
            ];
            return f.render_widget(Line::from(line), keys);
        }
        Mode::Capture => "Нажмите новую клавишу · Esc — отмена".into(),
        Mode::Confirm(_) => "y — да, ослабить · другая клавиша — нет".into(),
    };
    f.render_widget(Line::from(format!(" {hints}")).dim(), keys);
}

fn draw_list(f: &mut Frame, area: Rect, shot: &Shot, prefs: &Prefs) {
    let wide = |s: &str| Span::raw(s).width();
    let names = TABLE.iter().map(|e| wide(words::setting_title(e.key))).max().unwrap_or(0);
    let inside = usize::from(area.width).saturating_sub(2);
    // Рамка, отступ, два пробела между столбцами и самый длинный источник.
    let origin_room = wide(words::origin(Origin::Default)).max(wide(words::origin(Origin::Project)));
    let title_room = names.min(inside * 3 / 5);
    let value_room = inside.saturating_sub(title_room + origin_room + 5).clamp(6, 24);
    let pad = |text: &str, room: usize| format!("{text}{}", " ".repeat(room.saturating_sub(wide(text))));
    let mut items = Vec::new();
    let mut at = 0;
    let mut section = None;
    for (i, entry) in TABLE.iter().enumerate() {
        if section != Some(entry.section) {
            if section.is_some() {
                items.push(ListItem::new(""));
            }
            section = Some(entry.section);
            items.push(ListItem::new(words::section(entry.section).bold()));
        }
        let (value, origin) = settings::resolve(entry, &shot.files);
        if i == prefs.at {
            at = items.len();
        }
        let origin_text = words::origin(origin);
        let waiting = i == prefs.at && prefs.capturing();
        let shown = if waiting { "…".into() } else { cut(&words::shown(&value), value_room) };
        let mut line =
            vec![format!("  {} ", pad(&cut(words::setting_title(entry.key), title_room), title_room)).into()];
        if entry.key == "ui.theme" {
            // Образцы стоят на месте добивки: столбец источника не сдвигается.
            let samples = theme::samples(&shown);
            let rest = value_room.saturating_sub(wide(&shown) + 1 + samples.len());
            line.extend([shown.fg(WORK), " ".into()]);
            line.extend(samples);
            line.push(" ".repeat(rest).into());
        } else {
            line.push(pad(&shown, value_room).fg(WORK));
        }
        let origin_text = format!(" {origin_text}");
        line.push(if origin == Origin::Default { origin_text.dim() } else { origin_text.into() });
        items.push(ListItem::new(Line::from(line)));
        if i == prefs.at
            && let Mode::Pick(cursor) = prefs.mode
        {
            let now = words::shown(&value);
            let options = entry.options();
            let own = entry.free().then_some(words::OWN_NAME);
            let taken = options.contains(&now.as_str());
            for (k, word) in options.iter().copied().chain(own).enumerate() {
                let on = if k < options.len() { word == now } else { !taken };
                if k == cursor {
                    at = items.len();
                }
                let mut line = vec![format!("      {} {word}", if on { "●" } else { "○" }).into()];
                if entry.key == "ui.theme" && k < options.len() {
                    line.push(" ".repeat(10usize.saturating_sub(wide(word))).into());
                    line.extend(theme::samples(word));
                }
                items.push(ListItem::new(Line::from(line)));
            }
        }
    }
    let title = format!(" Настройки · правка — в «{}» ", words::origin(prefs.origin()));
    let list = theme::chosen(List::new(items).block(frame().title(title)));
    f.render_stateful_widget(list, area, &mut ListState::default().with_selected(Some(at)));
}

fn draw_help(f: &mut Frame, area: Rect, shot: &Shot, prefs: &Prefs) {
    let entry = prefs.entry();
    let block = frame().title(format!(" {} ", words::setting_title(entry.key)));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width);
    let mut text = format!(
        "`{}`\n\n{}\n\n## Допустимо\n{}\n\n## Значения\n- умолчание: {}",
        entry.key,
        words::setting_help(entry.key),
        words::allowed(entry.kind),
        words::shown(&entry.default),
    );
    for origin in [Origin::Person, Origin::Project] {
        if settings::named(&shot.files, origin, entry) {
            let own: Vec<Layer> = shot.files.iter().filter(|l| l.origin() == origin).cloned().collect();
            let value = settings::resolve_raw(entry, &own);
            text.push_str(&format!("\n- {}: {}", words::origin(origin), words::shown(&value)));
        }
    }
    let lines: Vec<Line> = page::lines(&text, width);
    f.render_widget(Paragraph::new(lines), inside);
}
