//! Окно настроек глазами человека: щелчки по названному, клавиши и файлы во временном доме.
//! Свой контекст, не `Desk`: имена и места на экране даёт только чтение с экрана.
use bdvr::first::{Branches, Folder};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use bdvr::pace::{Limits, Span, Window};
use bdvr::rate::Level;
use bdvr::setup::{Finding, Kind, Level as Weight, Loaded, Report, SKILLS};
use bdvr_desk::project::{Project, Stands};
use bdvr_desk::settings::{Facts, Measured, Now, Part, Typical};
use bdvr_desk::usage::{Account, Spent, Task, Usage};
use bdvr_native::app::{Live, Root};
use bdvr_native::settings::{self, Section, Settings};
use bdvr_native::state::{Place, State};
use gpui::{
    AnyWindowHandle, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, PlatformInput, ScrollDelta,
    ScrollEvent, TestAppContext, TestDispatcher, VisualTestContext, WindowHandle, point, px, size,
};

use jiff::civil::Weekday;

use super::reader::Node;
use super::{Desk, Screen, root};

/// Дом с настройками человека и проект `shop` в нём.
pub struct Home(pub PathBuf);

impl Home {
    pub fn new(name: &str, person: &str) -> Result<Self> {
        let home = std::env::temp_dir().join(format!("bdvr-native-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("shop/.bdvr"))?;
        let home = Self(home);
        std::fs::create_dir_all(home.person().parent().context("папка настроек")?)?;
        std::fs::write(home.person(), person)?;
        Ok(home)
    }

    pub fn person(&self) -> PathBuf {
        self.0.join(".config/bdvr/config.json")
    }

    pub fn project(&self) -> PathBuf {
        self.0.join("shop/.bdvr/config.json")
    }

    pub fn place(&self) -> Place {
        Place { home: self.0.clone(), project: self.0.join("shop") }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Значение ключа `queue.parallel` в файле; нет файла или ключа — `null`.
pub fn written(file: &Path, key: &str) -> Result<serde_json::Value> {
    if !file.exists() {
        return Ok(serde_json::Value::Null);
    }
    let all: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    Ok(all.pointer(&format!("/{}", key.replace('.', "/"))).cloned().unwrap_or_default())
}

/// Одно из двух окон: своё у каждого дерево имён и свои клавиши.
pub struct Pane(VisualTestContext);

impl Pane {
    pub fn settle(&mut self) -> Result<()> {
        for _ in 0..4 {
            self.0.run_until_parked();
            self.0.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
        Ok(())
    }

    /// Проходит время часов окна.
    pub fn wait(&mut self, millis: u64) -> Result<()> {
        self.0.executor().advance_clock(Duration::from_millis(millis));
        self.settle()
    }

    pub fn nodes(&mut self) -> Result<Vec<Node>> {
        let json = self.0.update(|window, _| window.debug_a11y_tree_json()).context("чтение с экрана не включено")?;
        let tree: serde_json::Value = serde_json::from_str(&json)?;
        let mut all = Vec::new();
        for node in tree["nodes"].as_object().context("нет узлов")?.values() {
            let aria = &node["aria"];
            let (Some(name), Some(role)) = (aria["label"].as_str(), aria["role"].as_str()) else { continue };
            let bounds = self.0.debug_bounds(name.to_owned().leak());
            all.push(Node { role: role.into(), name: name.into(), selected: aria["selected"].as_bool(), bounds });
        }
        Ok(all)
    }

    pub fn names(&mut self) -> Result<Vec<String>> {
        Ok(self.nodes()?.into_iter().map(|n| n.name).collect())
    }

    pub fn has(&mut self, name: &str) -> Result<bool> {
        Ok(self.names()?.iter().any(|n| n == name))
    }

    /// Щелчок по середине названного.
    pub fn click(&mut self, name: &str) -> Result<()> {
        let bounds = self.0.debug_bounds(name.to_owned().leak());
        let Some(bounds) = bounds else { anyhow::bail!("нет «{name}»: {:?}", self.names()?) };
        let at = bounds.center();
        self.0.simulate_mouse_move(at, None, Modifiers::default());
        self.0.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        self.0.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.settle()
    }

    /// Щелчок и тут же `then`: начатое щелчком в фоне ещё не сделано.
    pub fn click_then(&mut self, name: &str, then: impl FnOnce(&mut gpui::Window, &mut gpui::App)) -> Result<()> {
        let bounds = self.0.debug_bounds(name.to_owned().leak());
        let Some(bounds) = bounds else { anyhow::bail!("нет «{name}»: {:?}", self.names()?) };
        let position = bounds.center();
        self.0.simulate_mouse_move(position, None, Modifiers::default());
        self.0.update(|window, cx| {
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            let down = gpui::MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = gpui::MouseUpEvent { button, position, modifiers, click_count: 1 };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
            then(window, cx);
        });
        // Окна могло не стать.
        self.0.run_until_parked();
        Ok(())
    }

    /// Нажать на названном в доле `from` его ширины, провести до `to` и отпустить.
    pub fn drag(&mut self, name: &str, from: f32, to: f32) -> Result<()> {
        let bounds = self.0.debug_bounds(name.to_owned().leak()).context("нет того, что тащить")?;
        let at = |part: f32| point(bounds.left() + bounds.size.width * part, bounds.center().y);
        self.0.simulate_mouse_down(at(from), MouseButton::Left, Modifiers::default());
        self.settle()?;
        self.0.simulate_mouse_move(at(to), Some(MouseButton::Left), Modifiers::default());
        self.settle()?;
        self.0.simulate_mouse_up(at(to), MouseButton::Left, Modifiers::default());
        self.settle()
    }

    pub fn key(&mut self, stroke: &'static str) -> Result<()> {
        let stroke = Keystroke::parse(stroke)?;
        self.0.update(|window, cx| {
            let down = KeyDownEvent { keystroke: stroke.clone(), is_held: false, prefer_character_input: false };
            window.dispatch_event(PlatformInput::KeyDown(down), cx);
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: stroke }), cx);
        });
        // Окна могло не стать.
        self.0.run_until_parked();
        Ok(())
    }

    pub fn resize(&mut self, wide: f32, tall: f32) -> Result<()> {
        self.0.simulate_resize(size(px(wide), px(tall)));
        self.settle()
    }

    /// Колесо над правой частью окна, где прокручивается; минус — вниз.
    pub fn scroll(&mut self, by: f32) -> Result<()> {
        let extent = self.0.update(|window, _| window.viewport_size());
        let at = point(extent.width - px(60.), extent.height * 0.5);
        self.0.simulate_mouse_move(at, None, Modifiers::default());
        let delta = ScrollDelta::Pixels(point(px(0.), px(by)));
        let event = ScrollEvent { position: at, delta, ..Default::default() };
        self.0.update(|window, cx| {
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
        self.settle()
    }

    /// Следующий кадр через 16 мс часов окна; в ответ — сколько его рисовали.
    pub fn frame(&mut self) -> Result<Duration> {
        self.0.executor().advance_clock(Duration::from_millis(16));
        self.0.run_until_parked();
        Ok(self.0.update(|window, cx| {
            window.refresh();
            let started = std::time::Instant::now();
            window.draw(cx).clear(cx);
            started.elapsed()
        }))
    }

    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.0.simulate_input(text);
        self.settle()
    }

    pub fn update<R>(&mut self, change: impl FnOnce(&mut gpui::App) -> R) -> R {
        self.0.update(|_, cx| change(cx))
    }

    /// Имя того, что под клавиатурой.
    pub fn focused(&mut self) -> Result<Option<String>> {
        let json = self.0.update(|window, _| window.debug_a11y_tree_json()).context("чтение с экрана не включено")?;
        let tree: serde_json::Value = serde_json::from_str(&json)?;
        let id = tree["gpui_focus"].as_str().unwrap_or_default();
        Ok(tree["nodes"][id]["aria"]["label"].as_str().map(str::to_owned))
    }
}

/// Главное окно, дом и — когда открыли — окно настроек.
pub struct App {
    pub home: Home,
    pub main: Pane,
    root: Entity<Root>,
}

impl App {
    pub fn new(name: &str, person: &str) -> Result<Self> {
        let home = Home::new(name, person)?;
        let mut cx = TestAppContext::build_with_text_system(
            TestDispatcher::new(0),
            None,
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
        );
        let screen = Screen::read("Main")?;
        let window = cx.open_window(size(px(1440.), px(900.)), |window, cx| {
            let root = root(screen, false, None, None, cx);
            window.focus(root.focus(), cx);
            root
        });
        let root = window.root(&mut cx)?;
        let mut main = VisualTestContext::from_window(window.into(), &cx);
        main.simulate_accessibility_activation();
        let mut app = Self { home, main: Pane(main), root };
        app.stand(app.home.place())?;
        Ok(app)
    }

    /// Главное окно смотрит на этот проект.
    pub fn stand(&mut self, place: Place) -> Result<()> {
        let root = self.root.clone();
        self.main.update(|cx| {
            root.read(cx).shared().state.clone().update(cx, |state, cx| {
                state.moved(std::sync::mpsc::channel().0, place);
                cx.notify();
            });
        });
        self.main.settle()
    }

    pub fn window(&mut self) -> Option<WindowHandle<Settings>> {
        self.main.update(settings::window)
    }

    /// Уже открытое окно настроек.
    pub fn settings(&mut self) -> Result<Pane> {
        self.main.0.run_until_parked();
        let window = self.window().context("окно настроек не открылось")?;
        self.pane(window.into())
    }

    pub fn state(&mut self) -> Entity<State> {
        let root = self.root.clone();
        self.main.update(|cx| root.read(cx).shared().state.clone())
    }

    /// Глаза и клавиши другого окна той же программы.
    pub fn pane(&mut self, window: AnyWindowHandle) -> Result<Pane> {
        let mut cx = VisualTestContext::from_window(window, &self.main.0.cx);
        cx.simulate_accessibility_activation();
        // Уход из поля окно замечает, только пока оно впереди.
        #[expect(clippy::disallowed_methods)]
        cx.update(|window, _| window.activate_window());
        let mut pane = Pane(cx);
        pane.settle()?;
        Ok(pane)
    }

    /// Открывает окно со своими разделами.
    pub fn open_with(&mut self, sections: &'static [Section]) -> Result<Pane> {
        let state = self.root.clone();
        self.main.update(|cx| {
            let state = state.read(cx).shared().state.clone();
            settings::open_with(&state, Some(false), sections, cx);
        });
        self.settings()
    }

    pub fn person(&self, key: &str) -> Result<serde_json::Value> {
        written(&self.home.person(), key)
    }

    pub fn project(&self, key: &str) -> Result<serde_json::Value> {
        written(&self.home.project(), key)
    }
}

/// Снимок окна настроек: в доме две задачи сразу, как на образце.
pub fn picture(sample: &str, dark: bool, extent: (u32, u32)) -> Result<image::RgbaImage> {
    let person = match sample {
        "SetMoney" => r#"{"queue": {"parallel": 2, "day_budget": 100}}"#,
        "SetNotify" => r#"{"queue": {"call_command": "~/bin/bdvr-telegram"}}"#,
        "SetTerm" => r#"{"ui": {"theme": "nord"}}"#,
        "SetAccounts" => r#"{"queue": {"parallel": 2}, "accounts": [{"name": "work", "dir": "~/.claude-work"}]}"#,
        "SetFile" => {
            r#"{"accounts": [{"name": "work", "dir": "~/.claude-work"}], "queue": {"call_command": "~/bin/bdvr-telegram", "day_budget": 100, "parallel": 2}, "ui": {"theme": "nord"}}"#
        }
        _ => r#"{"queue": {"parallel": 2}}"#,
    };
    let home = Home::new(&format!("look-{sample}-{dark}-{}", extent.1), person)?;
    if sample == "SetFile" {
        // Как на образце: файл разложен по строкам, а рядом есть настройки прежней bdv.
        let laid: serde_json::Value = serde_json::from_str(person)?;
        std::fs::write(home.person(), format!("{laid:#}\n"))?;
        std::fs::create_dir_all(home.0.join(".config/bdv"))?;
        std::fs::write(home.0.join(".config/bdv/config.json"), "{}")?;
    }
    if sample == "SetSession" {
        std::fs::write(home.0.join("shop/.worktreeinclude"), ".env.testing\n")?;
        std::fs::write(home.0.join("shop/.bdvr/env"), "APP_KEY\nDB_PORT\nMAIL_MAILER\n")?;
    }
    if sample == "SetChecks" {
        checks_as_on_the_sample(&home)?;
    }
    let mut desk = Desk::open(Screen::read("Main")?, dark, (1440, 900))?;
    let state = desk.shared()?.state;
    let place = home.place();
    desk.update(|cx| {
        state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, place));
        settings::open(&state, Some(dark), cx);
    });
    desk.settle()?;
    let window = desk.update(settings::window).context("окно настроек не открылось")?;
    fit(&mut desk, window.into(), extent)?;
    let shown = match sample {
        "SetSession" => Some(("Сессия", "session.mcp")),
        "SetCode" => Some(("Код", "models.medium")),
        // Без ключа строка не подсвечена, как на образце, а внизу — первая.
        "SetChecks" => Some(("Проверка", "")),
        "SetReview" => Some(("Ревью", "")),
        "SetMoney" => Some(("Расходы", "")),
        "SetNotify" => Some(("Уведомления", "")),
        "SetTerm" => Some(("Терминал", "ui.theme")),
        "SetClean" => Some(("Уборка", "")),
        "SetAccounts" => Some(("Аккаунты", "")),
        "SetWindow" => Some(("Окно", "")),
        "Project" => Some(("Проект", "")),
        "SetFile" => Some(("Файл", "")),
        _ => None,
    };
    if let Some((name, key)) = shown {
        let facts = sample_facts()?;
        desk.cx.update_window(window.into(), |view, window, cx| {
            if let Ok(view) = view.downcast::<Settings>() {
                view.update(cx, |this, cx| this.show(name, key, facts, cx));
            }
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        desk.cx.run_until_parked();
        // Свои расходы и аккаунты окно уже прочитало: поверх них — те, что на образце.
        let usage = sample_usage(&home)?;
        desk.cx.update_window(window.into(), |view, window, cx| {
            if let Ok(view) = view.downcast::<Settings>() {
                view.update(cx, |this, cx| {
                    this.show_usage(usage, cx);
                    if sample == "Project" {
                        this.show_project(sample_project(), cx);
                    }
                });
            }
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
    }
    capture(&mut desk, window.into(), extent)
}

/// Снимок окна «Сочетания клавиш».
pub fn keys(dark: bool, extent: (u32, u32)) -> Result<image::RgbaImage> {
    let mut desk = Desk::open(Screen::read("Main")?, dark, (1440, 900))?;
    desk.update(|cx| bdvr_native::keys::open(Some(dark), cx));
    desk.settle()?;
    let window = desk.update(bdvr_native::keys::window).context("окно сочетаний не открылось")?;
    fit(&mut desk, window.into(), extent)?;
    capture(&mut desk, window.into(), extent)
}

/// Снимок строки быстрой задачи с названием образца.
pub fn quick(dark: bool) -> Result<image::RgbaImage> {
    use bdvr_native::quick;
    let home = Home::new("quick", "{}")?;
    let live = Live { wake: mpsc::channel().0, alive: Arc::new(()), place: home.place(), source: None };
    let mut desk = Desk::open_with(Screen::read("Main")?, dark, (1440, 900), Some(live), None)?;
    let root = home.0.clone();
    desk.update(|cx| {
        quick::install(root, Arc::new(|_, _, _| Ok(Vec::new())), cx);
        quick::call(cx);
    });
    desk.settle()?;
    let window = desk.update(|cx| quick::window(cx)).context("строка не открылась")?;
    desk.update(|cx| {
        window.update(cx, |quick, _, cx| {
            quick.title().clone().update(cx, |title, cx| title.set_text("Показывать остаток в карточке товара", cx));
        })
    })?;
    let extent = (quick::EXTENT.0 as u32, quick::EXTENT.1 as u32);
    fit(&mut desk, window.into(), extent)?;
    capture(&mut desk, window.into(), extent)
}

/// Окно нужного размера, нарисованное точка в точку.
fn fit(desk: &mut Desk, window: gpui::AnyWindowHandle, extent: (u32, u32)) -> Result<()> {
    desk.cx.update_window(window, |_, window, _| window.resize(size(px(extent.0 as f32), px(extent.1 as f32))))?;
    for _ in 0..3 {
        desk.cx.simulate_window_scale_factor_change(window, 1.);
        desk.cx.run_until_parked();
        desk.cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
    }
    Ok(())
}

fn capture(desk: &mut Desk, window: gpui::AnyWindowHandle, extent: (u32, u32)) -> Result<image::RgbaImage> {
    let picture = desk.cx.capture_screenshot(window)?;
    ensure!(picture.dimensions() == extent, "снимок {:?}, а не {extent:?}", picture.dimensions());
    Ok(picture)
}

/// Скрипт проверки с образца «Проверка».
const CHECK: &str = r#"#!/bin/sh
# Одна строка итога, остальное в файле
log=storage/logs/check.log
{ vendor/bin/pint --test &&
  vendor/bin/phpstan analyse --no-progress &&
  php artisan test --parallel; } > "$log" 2>&1 || {
  tail -n 20 "$log"; exit 1; }
echo "check: ok"
"#;

fn checks_as_on_the_sample(home: &Home) -> Result<()> {
    let shop = home.0.join("shop");
    std::fs::write(shop.join(".bdvr/check"), CHECK)?;
    std::fs::write(shop.join(".bdvr/guard"), "package.json\ncomposer.json\ndocker/entrypoint.sh\n")?;
    std::fs::write(home.project(), r#"{"checks": {"accept_minutes": 10}}"#)?;
    commit(&shop)
}

/// Всё, что лежит в папке, — в первый коммит ветки `develop`.
pub fn commit(shop: &Path) -> Result<()> {
    let steps: [&[&str]; 3] = [&["init", "-q", "-b", "develop"], &["add", "-A"], &["commit", "-qm", "0"]];
    for args in steps {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(shop)
            .args(["-c", "user.name=a", "-c", "user.email=a@b", "-c", "commit.gpgsign=false"])
            .args(args)
            .status()?;
        ensure!(done.success(), "git {args:?}");
    }
    Ok(())
}

/// Проверка готовности с образца «Проект».
pub fn sample_project() -> Project {
    let finding =
        |kind, level: Weight, what: &str, how: &str| Finding { kind, level, what: what.into(), how: how.into() };
    let findings = vec![
        finding(
            Kind::NoVerify,
            Weight::Fix,
            "Сессии не сказано, как проверить работу запуском проекта",
            "Нет скилла verify с командами запуска и проверки",
        ),
        finding(
            Kind::Loose,
            Weight::Fix,
            "Папка storage/pail не закрыта .gitignore",
            "Очередь вернёт задачу как «не всё закоммичено»",
        ),
        finding(
            Kind::OldSkills,
            Weight::Note,
            "Скилл bdvr-tickets отличается от вшитого в программу",
            "bdvr setup --skills --force",
        ),
    ];
    let loaded = [("CLAUDE.md", 62), (".claude/rules/tests.md", 22)];
    let loaded = loaded.map(|(path, lines)| Loaded { path: path.into(), lines, chars: lines * 40 }).to_vec();
    let skills =
        SKILLS.iter().map(|(name, _)| (*name, if *name == "bdvr-tickets" { Stands::Differs } else { Stands::Yes }));
    Project {
        report: Report { loaded, lines: 84, chars: 3360, findings },
        skills: skills.collect(),
        own_tasks: false,
        base: Some("develop".into()),
    }
}

/// Данные доски с образцов «Сессия» и «Код».
pub fn sample_facts() -> Result<Facts> {
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let at = now.with().hour(12).minute(40).second(0).build()?.timestamp();
    let parts = vec![(Part::Base, 8344), (Part::Files, 1487), (Part::Memory, 1600), (Part::Rule, 1099)];
    let now = Now { total: 12_530, parts, at, model: "sonnet".into(), dollars: 0.03 };
    let level =
        |level, low: u64, high: u64, tokens| Typical { level, secs: (low * 60, high * 60), tokens: Some(tokens) };
    let levels = vec![
        level(Level::Simple, 6, 13, 1_000_000),
        level(Level::Medium, 4, 15, 800_000),
        level(Level::Hard, 28, 36, 12_000_000),
    ];
    Ok(Facts {
        measured: Measured { now: Some(now), ..Measured::default() },
        levels,
        every: Some([3, 5]),
        editor: Some("phpstorm"),
    })
}

/// Аккаунты и расходы с образцов «Расходы» и «Аккаунты».
fn sample_usage(home: &Home) -> Result<Usage> {
    let zone = jiff::tz::TimeZone::system();
    let now = jiff::Timestamp::now();
    let next = |day, hour| -> Result<jiff::Timestamp> {
        let local = now.to_zoned_datetime(zone.clone());
        let at = local.nth_weekday(1, day)?.with().hour(hour).minute(0).second(0).subsec_nanosecond(0).build()?;
        Ok(at.timestamp())
    };
    let account = |name: &str, dir: &str, week, five, resets| {
        let window = |span, used, resets| Window { span, model: None, used, resets };
        let five_resets = now + jiff::SignedDuration::from_hours(2);
        let limits = Limits(vec![window(Span::Week, week, resets), window(Span::Session, five, five_resets)]);
        Account {
            name: name.into(),
            dir: home.0.join(dir),
            main: name == "main",
            exists: true,
            reading: Some((now - jiff::SignedDuration::from_mins(4), limits)),
            failed: false,
        }
    };
    let task = Task { issue: "shop-3".into(), number: "3".into(), tokens: 4_200_000, micros: 9_400_000 };
    Ok(Usage {
        accounts: vec![
            account("main", ".claude", 61., 42., next(Weekday::Monday, 9)?),
            account("work", ".claude-work", 18., 0., next(Weekday::Thursday, 15)?),
        ],
        spent: Some(Spent { task: Some(task), bug: None, run: Some(21_000_000), day: 34_000_000 }),
    })
}

/// Папка с образца `First`: готовый проект.
pub fn folder() -> Folder {
    let branches = Branches {
        template: Some("git-flow"),
        main: "develop".into(),
        found: true,
        release: Some("main".into()),
        tag: Some("v1.8.0".into()),
    };
    Folder {
        there: true,
        stack: Some("Laravel"),
        gate: Some(".bdvr/check".into()),
        missing: Vec::new(),
        branches: Some(branches),
    }
}

/// Очередь с образца `Main` в проекте временного дома.
pub fn project(tag: &str) -> Result<(Home, Desk)> {
    let home = Home::new(tag, "{}")?;
    let mut desk = Desk::open(Screen::read("Main")?, false, (1440, 900))?;
    let state = desk.shared()?.state;
    let place = home.place();
    desk.update(|cx| {
        state.update(cx, |state, _| {
            // Смена проекта убирает снимок: у показанного в окне он остаётся тем же.
            let view = state.view().cloned();
            state.moved(std::sync::mpsc::channel().0, place);
            view.into_iter().for_each(|view| state.show(view));
        })
    });
    Ok((home, desk))
}

/// Окно «Первый запуск» о папке `folder` поверх очереди с образца `Main`.
pub fn first(folder: Folder, dark: bool, extent: (u32, u32)) -> Result<image::RgbaImage> {
    let (_home, mut desk) = project(&format!("first-{dark}-{}-{}", extent.1, folder.missing.len()))?;
    let state = desk.shared()?.state;
    desk.update(|cx| bdvr_native::first::open_with(&state, Some(dark), folder, cx));
    desk.settle()?;
    let window = desk.update(bdvr_native::first::window).context("окно первого запуска не открылось")?;
    fit(&mut desk, window.into(), extent)?;
    capture(&mut desk, window.into(), extent)
}
