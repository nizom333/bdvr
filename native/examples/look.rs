//! Сходство окна с макетом: рисует экран на данных макета без окна на экране и сравнивает с образцом.
//! Зовёт scripts/native-look.sh; данные — native/demo/<Экран>.json, итог — target/native-look/<Экран>.png.

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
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
    let (left, right) = (258, w - 344);
    let areas = [
        ("панель слева", 0, 0, left, h),
        ("заголовок", left, 0, right - left, 86),
        ("путь", left, 86, right - left, 106),
        ("середина", left, 192, right - left, h - 192 - 166),
        ("шкала времени", left, h - 166, right - left, 166),
        ("инспектор", right, 0, w - right, h),
        ("всё окно", 0, 0, w, h),
    ];
    let count = |x: u32, y: u32, wide: u32, tall: u32| {
        (y..y + tall).flat_map(|row| (x..x + wide).map(move |i| row * w + i)).filter(|i| differs[*i as usize]).count()
    };
    areas.map(|(name, x, y, wide, tall)| (name, 100. * count(x, y, wide, tall) as f32 / (wide * tall) as f32)).into()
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
        names.sort();
    }
    for name in names {
        let screen = Screen::read(&name)?;
        let sample =
            image::open(shots.join(format!("{name}.png"))).with_context(|| format!("нет образца {name}"))?.to_rgba8();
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
        let mut desk = Desk::open(screen, args.dark, extent)?;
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
        let ours = desk.picture()?;
        // Образец снят в одном виде: с другой темой или размером сравнивать нечего.
        if args.dark || extent != own {
            let file =
                out.join(format!("{name}-{}x{}{}.png", extent.0, extent.1, if args.dark { "-dark" } else { "" }));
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
