//! Плавность без окна на экране: на данных макета нажимает задачи, меняет виды и размеры и печатает, самое долгое
//! рисование кадра, исчезал ли инспектор и прыгала ли середина. Зовёт scripts/native-feel.sh.

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::Duration;

use anyhow::{Result, ensure};
use bdvr_native::state::Pane;
use common::{Desk, Frame, Screen};

/// Норма кадра в сборке `--release`.
const LIMIT: Duration = Duration::from_millis(8);
const SIZES: [(u32, u32); 4] = [(720, 520), (1000, 700), (1440, 900), (2560, 1440)];

#[derive(Default)]
struct Seen {
    longest: Duration,
    place: String,
    frames: usize,
    clicks: usize,
    vanished: Vec<String>,
    jumped: Vec<String>,
}

impl Seen {
    /// `first` — кадр, с которым сравнивать: размер окна с тех пор не менялся.
    fn take(&mut self, frames: &[Frame], first: Frame, place: &str) {
        for frame in frames {
            self.frames += 1;
            if frame.took > self.longest {
                (self.longest, self.place) = (frame.took, place.to_owned());
            }
            let (was, is) = (first.layout, frame.layout);
            if (was.inspector > 0. || was.bar) && (is.inspector != was.inspector || is.bar != was.bar) {
                self.vanished.push(place.to_owned());
            }
            if frame.middle != first.middle {
                self.jumped.push(format!("{place}: {:?} вместо {:?}", frame.middle, first.middle));
            }
        }
    }
}

fn main() -> Result<()> {
    let screen = Screen::read("Main")?;
    let ids: Vec<String> = screen.view.queue.iter().map(|r| r.id.clone()).collect();
    let mut desk = Desk::open(screen, false, (1440, 900))?;
    desk.activate()?;
    let mut seen = Seen::default();
    for extent in SIZES {
        desk.frames.clear();
        desk.resize(extent)?;
        // Само изменение размера: считается только время, место ещё новое.
        let resized = std::mem::take(&mut desk.frames);
        let first = *resized.last().ok_or_else(|| anyhow::anyhow!("кадров нет"))?;
        for frame in &resized {
            if frame.took > seen.longest {
                (seen.longest, seen.place) = (frame.took, format!("{extent:?}, новый размер"));
            }
        }
        for pane in [Pane::Scheme, Pane::Kanban, Pane::List, Pane::Scheme] {
            let place = format!("{extent:?}, {pane:?}");
            desk.open_pane(pane)?;
            for _ in 0..30 {
                desk.wait(16)?;
            }
            for id in &ids {
                let Some((x, y)) = desk.spot(id)? else { continue };
                if x < extent.0 as f32 && y < extent.1 as f32 {
                    desk.click(x, y)?;
                    desk.wait(16)?;
                    seen.clicks += 1;
                }
            }
            seen.take(&std::mem::take(&mut desk.frames), first, &place);
        }
    }
    ensure!(seen.clicks > 0, "ни одна задача не нажалась");
    let yes = |found: &[String]| found.first().map_or_else(|| "нет".to_owned(), |f| format!("да, {f}"));
    println!("кадров {}, нажатий по задачам {}", seen.frames, seen.clicks);
    println!("самое долгое рисование кадра: {:.1} мс ({})", seen.longest.as_secs_f32() * 1000., seen.place);
    println!("инспектор или полоса исчезали: {}", yes(&seen.vanished));
    println!("середина прыгала: {}", yes(&seen.jumped));
    let slow = !cfg!(debug_assertions) && seen.longest > LIMIT;
    ensure!(!slow && seen.vanished.is_empty() && seen.jumped.is_empty(), "норма не выполнена");
    Ok(())
}
