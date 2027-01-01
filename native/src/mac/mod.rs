//! Программа на Mac и без окна: значок в строке меню, число и меню в Dock, уведомления, общее сочетание клавиш,
//! запуск при входе.
//! Ставит всё это только `main.rs`: у тестов и снимков своё `Face`, строки меню человека они не трогают.
mod dock;
#[allow(unsafe_code)]
mod hotkey;
#[allow(unsafe_code)]
mod login;
pub mod menu;
pub mod notice;
pub mod notify;
#[allow(unsafe_code)]
mod status;
pub(crate) mod words;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bdvr_desk::act::{self as desk, Act};
use bdvr_desk::briefs::{Brief, Briefs};
use gpui::{Action, App, AppContext as _, Global, QuitMode, Subscription, Task};

use self::menu::{Deed, Tray};
use crate::app::Root;
use crate::parts::{Worn, own};
use crate::{commands, last, popped, quick};

/// Чаще незачем: в покое шаг — несколько `stat` на проект.
const EVERY: Duration = Duration::from_secs(2);

/// Как часто смотреть, не настали ли часы очереди: в расписании они целые, и минута не заметна.
const WAKES: Duration = Duration::from_secs(60);

/// Строка меню в Dock: её отдаёт сама GPUI.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = bdvr, no_json)]
struct Do(Deed);

/// Рисует значок и число; `bool` — включён ли значок в строке меню.
type Paint = Box<dyn FnMut(&Tray, bool, &mut App)>;
/// Включает и выключает вход в Mac; отказ — словами.
type Login = Arc<dyn Fn(bool) -> Result<(), String> + Send + Sync>;
/// Разрешены ли уведомления; ждёт ответа человека, поэтому зовётся в стороне.
type Allowed = Arc<dyn Fn() -> Option<bool> + Send + Sync>;
type Teller = Box<dyn FnMut(notify::Tell, &mut App)>;

/// Чем программа видна вне своих окон.
pub struct Face {
    pub paint: Paint,
    pub login: Login,
    pub allowed: Allowed,
    pub tell: Teller,
    /// Берёт общее сочетание быстрой задачи; `false` — занято.
    pub claim: fn(&App) -> bool,
}

impl Face {
    pub fn real() -> Self {
        let (mut status, mut dock) = (None, dock::Dock::default());
        let paint = move |tray: &Tray, icon: bool, cx: &mut App| {
            dock.paint(tray, cx);
            if !icon {
                status = None;
            } else if status.is_none() {
                status = status::Status::new(cx);
            }
            if let Some(status) = &mut status {
                status.paint(tray);
            }
        };
        Self {
            paint: Box::new(paint),
            login: Arc::new(login::set),
            allowed: Arc::new(notify::allowed),
            tell: Box::new(notify::tell),
            claim: hotkey::claim,
        }
    }
}

struct Life {
    home: PathBuf,
    tray: Tray,
    /// `None` — рисуется в этот миг.
    face: Option<Paint>,
    login: Login,
    allowed: Allowed,
    /// `None` — говорит в этот миг.
    tell: Option<Teller>,
    calls: notify::Calls,
    /// Что системе уже сказано о входе в Mac.
    logs_in: bool,
    /// Главное окно открыто.
    main: bool,
    _kept: (Vec<Subscription>, [Task<()>; 2]),
}

impl Global for Life {}

/// Заводит жизнь без окна. Зовут один раз, после `parts::wear`, `quick::install` и до первого окна.
pub fn install(home: PathBuf, face: Face, cx: &mut App) {
    cx.on_action(|Do(deed): &Do, cx| {
        let deed = deed.clone();
        cx.defer(move |cx| act(deed, cx));
    });
    let kept = vec![cx.observe_global::<Worn>(worn), cx.on_window_closed(|cx, _| closed(cx))];
    let watched = home.clone();
    let watch = cx.spawn(async move |cx| {
        let mut briefs = Briefs::new(&watched);
        loop {
            let (back, seen) = cx
                .background_spawn(async move {
                    let seen = briefs.step();
                    (briefs, seen)
                })
                .await;
            briefs = back;
            match seen {
                Ok(Some(seen)) => cx.update(|cx| know(seen, cx)),
                Ok(None) => {}
                // Прочтётся в следующий раз, а пока верно прежнее.
                Err(e) => eprintln!("проекты не прочитались: {e}"),
            }
            cx.background_executor().timer(EVERY).await;
        }
    });
    // Отдельно от значка: начало очереди идёт секунды, и он бы на это время застыл.
    let sleeper = home.clone();
    let wake = cx.spawn(async move |cx| {
        loop {
            let home = sleeper.clone();
            let failed = cx.background_spawn(async move { bdvr_desk::wake::step(&home, "bdvr") }).await;
            failed.iter().for_each(|why| eprintln!("{why}"));
            cx.background_executor().timer(WAKES).await;
        }
    });
    let logs_in = own().login;
    cx.set_global(Life {
        home,
        tray: Tray::default(),
        face: Some(face.paint),
        login: face.login,
        allowed: face.allowed,
        tell: Some(face.tell),
        calls: notify::Calls::new(),
        logs_in,
        main: false,
        _kept: (kept, [watch, wake]),
    });
    // Настройку могли поправить в файле, пока программа не работала.
    log_in(logs_in, false, cx);
    live_on(cx);
    paint(cx);
    notify::listen(cx);
    if !(face.claim)(cx) {
        quick::keyless(cx);
        notice::once(&notice::KEYLESS, cx.global::<Life>().home.clone(), cx);
    }
}

/// Проекты стали другими.
pub fn know(briefs: Vec<Brief>, cx: &mut App) {
    cx.global_mut::<Life>().tray.know(briefs);
    paint(cx);
    notify::look(cx);
}

/// Проект главного окна, даже закрытого.
pub(crate) fn shown(cx: &App) -> Option<PathBuf> {
    cx.try_global::<Life>()?.tray.shown().map(PathBuf::from)
}

/// В главном окне показан этот проект.
pub fn showing(project: PathBuf, cx: &mut App) {
    if cx.has_global::<Life>() {
        let life = cx.global_mut::<Life>();
        life.main = true;
        life.tray.showing(project);
        paint(cx);
    }
}

/// Нажали значок в Dock, а окон нет.
pub fn reopen(cx: &mut App) {
    if cx.has_global::<Life>() {
        // GPUI зовёт отсюда мимо своего цикла: отложенное само бы не выполнилось.
        cx.spawn(async move |cx| cx.update(|cx| act(Deed::Open, cx))).detach();
    }
}

/// Без значка закрытое окно вернуть было бы неоткуда: тогда программа кончается вместе с ним.
fn live_on(cx: &mut App) {
    cx.set_quit_mode(if own().icon { QuitMode::Explicit } else { QuitMode::LastWindowClosed });
}

fn paint(cx: &mut App) {
    let life = cx.global_mut::<Life>();
    let Some(mut face) = life.face.take() else { return };
    let tray = std::mem::take(&mut life.tray);
    face(&tray, own().icon, cx);
    let life = cx.global_mut::<Life>();
    (life.face, life.tray) = (Some(face), tray);
}

/// В настройках «Окно» выбрали другое.
fn worn(cx: &mut App) {
    live_on(cx);
    let on = own().login;
    if std::mem::replace(&mut cx.global_mut::<Life>().logs_in, on) != on {
        log_in(on, true, cx);
    }
    paint(cx);
}

/// `asked` — человек только что нажал: отказ ему показывают.
fn log_in(on: bool, asked: bool, cx: &mut App) {
    let login = cx.global::<Life>().login.clone();
    let done = cx.background_spawn(async move { login(on) });
    cx.spawn(async move |cx| {
        let Err(why) = done.await else { return };
        cx.update(|cx| match asked {
            true => {
                cx.global_mut::<Life>().tray.complain(Some(why));
                paint(cx);
            }
            false => eprintln!("вход в Mac: {why}"),
        });
    })
    .detach();
}

fn closed(cx: &mut App) {
    commands::rest(cx);
    let open = cx.windows().iter().any(|w| w.downcast::<Root>().is_some());
    let life = cx.global_mut::<Life>();
    if std::mem::replace(&mut life.main, open) && !open && own().icon {
        let home = life.home.clone();
        notice::once(&notice::CLOSED, home, cx);
    }
}

/// Делает строку меню.
pub fn act(deed: Deed, cx: &mut App) {
    let life = cx.global_mut::<Life>();
    match deed {
        Deed::Quit => cx.quit(),
        Deed::Quick => quick::call(cx),
        Deed::Open => {
            let project = life.tray.shown().map_or_else(|| last::project(&life.home, None), PathBuf::from);
            popped::front(Some(project), |_| {}, cx);
        }
        Deed::Show { project, issue } => popped::front(
            Some(project),
            |state| {
                if let Some(issue) = issue {
                    // Позвали к вопросу: в пущенном времени его на экране нет.
                    state.see(None);
                    state.go_to(crate::state::Room::Queue);
                    state.pick(issue);
                }
            },
            cx,
        ),
        Deed::Pause { project, on } => send(project, None, if on { Act::Pause } else { Act::Resume }, cx),
        Deed::Answer { project, key, at } => {
            let act = life.tray.answer(&project, &key, at);
            if let Some(act) = act {
                send(project, Some(key), act, cx);
            }
            paint(cx);
        }
    }
}

/// Та же дорога, что у окна: `desk::perform`. `key` — вопрос, на который отвечают.
fn send(project: PathBuf, key: Option<String>, act: Act, cx: &mut App) {
    let home = cx.global::<Life>().home.clone();
    let to = project.clone();
    let done = cx.background_spawn(async move { desk::perform(&home, &to, act) });
    cx.spawn(async move |cx| {
        let done = done.await;
        cx.update(|cx| {
            let tray = &mut cx.global_mut::<Life>().tray;
            match (done, key) {
                (Ok(()), _) => tray.complain(None),
                (Err(why), Some(key)) => tray.refused(&project, &key, &why),
                (Err(why), None) => tray.complain(Some(crate::words::refusal(&why))),
            }
            paint(cx);
        });
    })
    .detach();
}
