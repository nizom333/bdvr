//! Сходство окна с макетом: рисует экран на данных макета без окна на экране и сравнивает с образцом.
//! Зовёт scripts/native-look.sh; данные — native/demo/<Экран>.json, итог — target/native-look/<Экран>.png.

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use bdvr_native::parts::Icon;
use bdvr_native::popped::{self, Kind};
use bdvr_native::settings::{Control, Group, Row, Section, Side, View, When};
use bdvr_native::state::Room;
use common::{Desk, Screen};
use image::{Rgba, RgbaImage, imageops};

/// Точка отличается, если какой-то из цветов разошёлся больше: меньшее — сглаживание букв.
const NOISE: u8 = 16;
/// На образце вокруг окна рабочий стол: слева и справа по 6, сверху ещё полоса меню 28, снизу 6.
const DESK: (u32, u32) = (6, 28);
const GAP: u32 = 16;

struct Args {
    names: Vec<String>,
    dark: bool,
    width: Option<u32>,
    height: Option<u32>,
}

fn args() -> Result<Args> {
    let mut args = Args { names: Vec::new(), dark: false, width: None, height: None };
    let mut rest = std::env::args().skip(1);
    while let Some(arg) = rest.next() {
        let mut number =
            || rest.next().and_then(|n| n.parse().ok()).with_context(|| format!("{arg}: нужно число точек"));
        match arg.as_str() {
            "--dark" => args.dark = true,
            "--width" => args.width = Some(number()?),
            "--height" => args.height = Some(number()?),
            flag if flag.starts_with('-') => bail!("нет параметра {flag}"),
            name => args.names.push(name.into()),
        }
    }
    Ok(args)
}

/// Доли отличий по областям окна: слева панель 258, справа инспектор 344, сверху заголовок и путь, снизу шкала.
fn shares(differs: &[bool], w: u32, h: u32) -> Vec<(&'static str, f32)> {
    let count = |x: u32, y: u32, wide: u32, tall: u32| {
        (y..y + tall).flat_map(|row| (x..x + wide).map(move |i| row * w + i)).filter(|i| differs[*i as usize]).count()
    };
    let share = |(name, x, y, wide, tall)| (name, 100. * count(x, y, wide, tall) as f32 / (wide * tall) as f32);
    let whole = ("всё окно", 0, 0, w, h);
    // Строка поверх чужих окон на области не делится.
    if h < 86 + 106 + 166 {
        return vec![share(whole)];
    }
    let (left, right) = (258, w - 344);
    let areas = [
        ("панель слева", 0, 0, left, h),
        ("заголовок", left, 0, right - left, 86),
        ("путь", left, 86, right - left, 106),
        ("середина", left, 192, right - left, h - 192 - 166),
        ("шкала времени", left, h - 166, right - left, 166),
        ("инспектор", right, 0, w - right, h),
        whole,
    ];
    areas.map(share).into()
}

/// Отдельное окно на образце: шириной 820, а где слева и сверху и какой высоты — вот.
const POPPED: u32 = 820;
const TASK: (u32, u32, u32) = (310, 154, 620);
const SESSION: (u32, u32, u32) = (380, 218, 560);

/// Снимает одно отдельное окно и сравнивает с его местом на образце.
fn popped_look(screen: Screen, sample: &RgbaImage, dark: bool, file: &Path) -> Result<f32> {
    let id = screen.popped.clone().context("чьё окно")?;
    let (kind, (left, top, tall)) = if screen.task { (Kind::Task, TASK) } else { (Kind::Session, SESSION) };
    let theirs = imageops::crop_imm(sample, left, top, POPPED, tall).to_image();
    let mut desk = Desk::open(screen, dark, (sample.width() - 2 * DESK.0, sample.height() - DESK.0 - DESK.1))?;
    let state = desk.shared()?.state;
    let session = desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick(id.clone());
            cx.notify();
        });
        state.read(cx).card().and_then(|c| c.session.clone())
    });
    if kind == Kind::Session {
        desk.serve(common::tty::shown(&session.context("у задачи нет сессии")?))?;
    }
    desk.update(|cx| state.update(cx, |state, cx| state.popout(&id, kind, cx)));
    desk.settle()?;
    let window = desk.update(|cx| popped::windows(cx)).pop().context("окно не открылось")?;
    if kind == Kind::Session {
        desk.until("терминал образца", |d| {
            d.update(|cx| {
                let session = window.read(cx)?.session().context("не окно сессии")?;
                let shown = session.read(cx).terminal().map(|t| t.read(cx).text().join("\n"));
                Ok(shown.is_some_and(|t| t.contains("Пишет тест")))
            })
        })?;
    }
    let ours = desk.picture_of(window)?;
    let shares = compare(&theirs, &ours, file)?;
    shares.last().map(|s| s.1).context("нечего сравнивать")
}

/// Окно «Сочетания клавиш» на образце: слева, сверху, ширина и высота.
const KEYS: &str = "Keys";
const KEYS_AT: (u32, u32, u32, u32) = (280, 119, 880, 690);

fn keys_look(shots: &Path, out: &Path, dark: bool) -> Result<()> {
    let (left, top, wide, tall) = KEYS_AT;
    let ours = common::settings::keys(dark, (wide, tall))?;
    let file = out.join(if dark { "Keys-dark.png" } else { "Keys.png" });
    println!("{KEYS}: {}", file.display());
    if dark {
        return Ok(ours.save(&file)?);
    }
    let sample = image::open(shots.join("Keys.png")).context("нет образца Keys")?.to_rgba8();
    let shares = compare(&imageops::crop_imm(&sample, left, top, wide, tall).to_image(), &ours, &file)?;
    println!("  {:<14} {:>5.1}%", "всё окно", shares.last().context("нечего сравнивать")?.1);
    Ok(())
}

/// Экраны окна настроек: их данные — файлы во временном доме, а не доска.
const MARGIN: u32 = 24;
const SETTINGS: [&str; 13] = [
    "Project",
    "SetFile",
    "SetWindow",
    "SetAccounts",
    "SetChecks",
    "SetClean",
    "SetCode",
    "SetMoney",
    "SetNotify",
    "SetReview",
    "SetSession",
    "SetTerm",
    "Settings",
];

/// Окно настроек со своим размером и своими файлами.
fn settings_look(name: &str, shots: &Path, out: &Path, dark: bool, asked: (Option<u32>, Option<u32>)) -> Result<()> {
    let sample =
        image::open(shots.join(format!("{name}.png"))).with_context(|| format!("нет образца {name}"))?.to_rgba8();
    // Образцы новых разделов сняты с полями и тенью: окно — внутри них.
    let sample = match name {
        "Settings" => sample,
        _ => image::imageops::crop_imm(
            &sample,
            MARGIN,
            MARGIN,
            sample.width() - 2 * MARGIN,
            sample.height() - 2 * MARGIN,
        )
        .to_image(),
    };
    let own = sample.dimensions();
    let extent = (asked.0.unwrap_or(own.0), asked.1.unwrap_or(own.1));
    let ours = common::settings::picture(name, dark, extent)?;
    if dark || extent != own {
        let file = out.join(format!("{name}-{}x{}{}.png", extent.0, extent.1, if dark { "-dark" } else { "" }));
        ours.save(&file)?;
        println!("{name}: образца для такого вида нет, только наш снимок: {}", file.display());
        return Ok(());
    }
    let file = out.join(format!("{name}.png"));
    println!("{name}: {}", file.display());
    let shares = compare(&sample, &ours, &file)?;
    println!("  {:<14} {:>5.1}%", "всё окно", shares.last().context("нечего сравнивать")?.1);
    Ok(())
}

/// «Найти или выполнить» на образце: набрано «лимит», а таких настроек в окне пока нет — они здесь свои.
const FIND: &str = "Find";
const GUIDE: &str = "Guide";
/// Окно «Первый запуск» на образце.
const FIRST: &str = "First";
const FIRST_AT: (u32, u32, u32, u32) = (200, 94, 640, 560);

fn first_look(shots: &Path, out: &Path, dark: bool, tall: Option<u32>) -> Result<()> {
    let (left, top, wide, own) = FIRST_AT;
    let tall = tall.unwrap_or(own);
    let ours = common::settings::first(common::settings::folder(), dark, (wide, tall))?;
    if dark || tall != own {
        let file = out.join(format!("First-{wide}x{tall}{}.png", if dark { "-dark" } else { "" }));
        println!("{FIRST}: образца для такого вида нет, только наш снимок: {}", file.display());
        return Ok(ours.save(&file)?);
    }
    let file = out.join("First.png");
    println!("{FIRST}: {}", file.display());
    let sample = image::open(shots.join("First.png")).context("нет образца First")?.to_rgba8();
    let shares = compare(&imageops::crop_imm(&sample, left, top, wide, own).to_image(), &ours, &file)?;
    println!("  {:<14} {:>5.1}%", "всё окно", shares.last().context("нечего сравнивать")?.1);
    Ok(())
}

/// Строка быстрой задачи: на образце она лежит поверх чужого стола.
const QUICK: &str = "Quick";
const QUICK_AT: (u32, u32) = (170, 150);

fn quick_look(shots: &Path, out: &Path, dark: bool) -> Result<()> {
    let ours = common::settings::quick(dark)?;
    let file = out.join(if dark { "Quick-dark.png" } else { "Quick.png" });
    println!("{QUICK}: {}", file.display());
    if dark {
        return Ok(ours.save(&file)?);
    }
    let sample = image::open(shots.join("Quick.png")).context("нет образца Quick")?.to_rgba8();
    let (wide, tall) = ours.dimensions();
    let theirs = imageops::crop_imm(&sample, QUICK_AT.0, QUICK_AT.1, wide, tall).to_image();
    let shares = compare(&theirs, &ours, &file)?;
    println!("  {:<14} {:>5.1}%", "всё окно", shares.last().context("нечего сравнивать")?.1);
    Ok(())
}

const fn limit(key: &'static str, title: &'static str) -> Row {
    let control = Control::Segments(&[]);
    Row { key, title, hint: "", why: "лимит", when: When::Now, glyph: Icon::Settings, control }
}

const LIMITS: &[Section] = &[Section {
    name: "Расходы",
    about: "",
    glyph: Icon::Settings,
    side: Side::Program,
    groups: &[Group {
        title: "",
        view: View::Rows,
        rows: &[
            limit("queue.week_limit", "Остановка по неделе"),
            limit("queue.cap", "Потолок задачи в долларах"),
            limit("queue.cap_tokens", "Потолок задачи"),
            limit("queue.cap_tokens_bug", "Потолок бага"),
            limit("queue.budget", "Предел одного запуска"),
            limit("queue.day_budget", "Предел на сутки"),
        ],
    }],
}];

fn find(desk: &mut Desk) -> Result<()> {
    let window = desk.window();
    desk.update(|cx| {
        bdvr_native::commands::install(cx);
        window.update(cx, |root, window, cx| root.find_among(LIMITS, window, cx))
    })?;
    desk.settle()?;
    desk.type_text("лимит")?;
    desk.wait(400)
}

/// Образец, наше и разница рядом, одной картинкой.
fn compare(theirs: &RgbaImage, ours: &RgbaImage, file: &Path) -> Result<Vec<(&'static str, f32)>> {
    let (w, h) = theirs.dimensions();
    let mut differs = Vec::with_capacity((w * h) as usize);
    let marks = RgbaImage::from_fn(w, h, |_, _| Rgba([0; 4]));
    let mut all = RgbaImage::from_pixel(w * 3 + GAP * 2, h, Rgba([0x80, 0x84, 0x8c, 255]));
    let mut marks = marks;
    for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
        let (a, b) = (theirs.get_pixel(x, y).0, ours.get_pixel(x, y).0);
        let off = (0..3).any(|k| a[k].abs_diff(b[k]) > NOISE);
        let pale = 180 + ((u32::from(a[0]) + u32::from(a[1]) + u32::from(a[2])) / 12) as u8;
        marks.put_pixel(x, y, Rgba(if off { [230, 0, 120, 255] } else { [pale, pale, pale, 255] }));
        differs.push(off);
    }
    for (n, image) in [theirs, ours, &marks].into_iter().enumerate() {
        imageops::replace(&mut all, image, i64::from(n as u32 * (w + GAP)), 0);
    }
    all.save(file)?;
    Ok(shares(&differs, w, h))
}

fn main() -> Result<()> {
    let args = args()?;
    let shots = PathBuf::from(std::env::var_os("SHOTS").context("не задана папка образцов SHOTS")?);
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo");
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/native-look");
    std::fs::create_dir_all(&out)?;
    let mut names = args.names;
    if names.is_empty() {
        let files = std::fs::read_dir(&demo)?.collect::<std::io::Result<Vec<_>>>()?;
        names = files.iter().filter_map(|f| f.path().file_stem()?.to_str().map(str::to_owned)).collect();
        names.extend(SETTINGS.map(String::from));
        names.push(KEYS.into());
        names.push(FIND.into());
        names.push("Tour".into());
        names.push(GUIDE.into());
        names.push(FIRST.into());
        names.push(QUICK.into());
        names.sort();
    }
    for name in names {
        if name == KEYS {
            keys_look(&shots, &out, args.dark)?;
            continue;
        }
        if name == QUICK {
            quick_look(&shots, &out, args.dark)?;
            continue;
        }
        if name == FIRST {
            first_look(&shots, &out, args.dark, args.height)?;
            continue;
        }
        if SETTINGS.contains(&name.as_str()) {
            settings_look(&name, &shots, &out, args.dark, (args.width, args.height))?;
            continue;
        }
        let screen = Screen::read(&name)?;
        let sample =
            image::open(shots.join(format!("{name}.png"))).with_context(|| format!("нет образца {name}"))?.to_rgba8();
        if screen.popped.is_some() {
            let file = out.join(format!("{name}.png"));
            println!("{name}: {}", file.display());
            println!("  {:<14} {:>5.1}%", "всё окно", popped_look(screen, &sample, args.dark, &file)?);
            continue;
        }
        let theirs = if screen.bare {
            sample
        } else {
            let (w, h) = (sample.width() - 2 * DESK.0, sample.height() - DESK.0 - DESK.1);
            imageops::crop_imm(&sample, DESK.0, DESK.1, w, h).to_image()
        };
        let own = theirs.dimensions();
        let extent = (args.width.unwrap_or(own.0), args.height.unwrap_or(own.1));
        // На образце выбрана задача, чью карточку принёс экран.
        let starts = screen.starts.is_some();
        let asked = screen.first.clone().filter(|_| screen.review.is_some());
        let picked = asked.or_else(|| screen.cards.keys().next().cloned()).filter(|_| !starts);
        let reading = screen.reading;
        let chosen = screen.tasks.clone();
        let boards = screen.kanban;
        let session = screen.session.clone();
        let form = screen.create.clone();
        let tour = screen.tour.clone();
        let (dark, at) = (screen.dark, screen.at);
        let picked = picked.or_else(|| screen.picked.clone());
        let mut desk = Desk::open(screen, args.dark || dark, extent)?;
        if let Some(form) = form {
            desk.new_task(&form)?;
        }
        if starts {
            let state = desk.shared()?.state;
            desk.update(|cx| {
                state.update(cx, |state, cx| {
                    state.go_to(Room::Start);
                    cx.notify();
                })
            });
            desk.settle()?;
            // Время выбирают после первого ответа «Начать»: он ставит своё.
            if at.is_some() {
                let state = desk.shared()?.state;
                desk.update(|cx| {
                    state.update(cx, |state, cx| {
                        state.choose_at(at);
                        cx.notify();
                    })
                });
                desk.settle()?;
            }
        }
        if let Some(id) = picked {
            let state = desk.shared()?.state;
            desk.update(|cx| {
                state.update(cx, |state, cx| {
                    state.pick(id);
                    cx.notify();
                })
            });
            desk.settle()?;
        }
        if let Some(mode) = session {
            let id = desk.shared()?.state;
            let id =
                desk.update(|cx| id.read(cx).card().and_then(|c| c.session.clone())).context("у задачи нет сессии")?;
            desk.sit(common::tty::shown(&id), mode == "full")?;
            // Последняя строка образца: картинка дошла целиком.
            desk.until("терминал образца", |d| {
                let shown = d.screen()?;
                Ok(shown.contains("ждать придётся") || shown.contains("Пишет тест"))
            })?;
        }
        if reading {
            desk.read()?;
        }
        if !chosen.is_empty() {
            desk.choose(&chosen)?;
        }
        if boards {
            desk.boards()?;
        }
        if let Some((id, step)) = tour {
            let state = desk.shared()?.state;
            desk.update(|cx| {
                state.update(cx, |state, cx| {
                    state.pick(id);
                    state.start_tour(false);
                    state.tour_move(step as isize);
                    cx.notify();
                })
            });
            desk.settle()?;
        }
        if name == FIND {
            find(&mut desk)?;
        }
        if name == GUIDE {
            desk.guide()?;
            // Места названы вторым кадром.
            desk.settle()?;
        }
        let ours = desk.picture()?;
        // Образец снят в одном виде: с другой темой или размером сравнивать нечего.
        if (args.dark && !dark) || extent != own {
            let suffix = if args.dark || dark { "-dark" } else { "" };
            let file = out.join(format!("{name}-{}x{}{suffix}.png", extent.0, extent.1));
            ours.save(&file)?;
            println!("{name}: образца для такого вида нет, только наш снимок: {}", file.display());
            continue;
        }
        let file = out.join(format!("{name}.png"));
        println!("{name}: {}", file.display());
        for (area, share) in compare(&theirs, &ours, &file)? {
            println!("  {area:<14} {share:>5.1}%");
        }
    }
    Ok(())
}
