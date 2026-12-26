//! Выбор задачи мышью и клавишами.
#![cfg(target_os = "macos")]

mod common;

use anyhow::Result;
use common::{Desk, Screen};

#[test]
fn a_click_and_an_arrow_pick_a_task_at_once() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    let picked = |desk: &mut Desk| desk.root(|root| root.picked().map(str::to_owned));
    assert_eq!(picked(&mut desk)?.as_deref(), Some("shop-pay.3"), "сперва та, что ждёт человека");
    desk.click(80., 158.)?;
    assert_eq!(picked(&mut desk)?.as_deref(), Some("shop-pay.4"));
    desk.key("down")?;
    assert_eq!(picked(&mut desk)?.as_deref(), Some("shop-pay.5"));
    Ok(())
}

#[test]
fn every_mock_screen_is_drawn_in_both_themes_and_at_the_smallest_size() -> Result<()> {
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/demo"))? {
        let path = file?.path();
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        for (dark, extent) in [(false, (1428, 866)), (true, (720, 520))] {
            let picture = Desk::open(Screen::read(&name)?, dark, extent)?.picture()?;
            assert_eq!(picture.dimensions(), extent, "{name}");
            let first = *picture.get_pixel(0, 0);
            assert!(picture.pixels().any(|p| *p != first), "{name}: пустое окно");
        }
    }
    Ok(())
}
