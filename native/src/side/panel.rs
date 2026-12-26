//! Ширина панели и сжатие до значков: своё у каждого компьютера, в снимок очереди не идёт.
use std::path::PathBuf;

pub const WIDTH: f32 = crate::theme::size::SIDE;
pub const MIN: f32 = 200.;
pub const MAX: f32 = 360.;
/// Уже этого окну не хватает на полную панель.
const NARROW: f32 = 1000.;
/// Поле вокруг панели.
pub const MARGIN: f32 = 8.;
/// На Mac уже 76 точек три кнопки системы вылезли бы за панель.
const COMPACT: f32 = if cfg!(target_os = "macos") { 76. } else { 56. };

pub struct Panel {
    width: f32,
    folded: bool,
    narrow: bool,
    /// Развёрнутая в узком окне остаётся такой, пока окно не станет широким или снова узким.
    forced: Option<bool>,
    file: Option<PathBuf>,
}

impl Panel {
    pub fn load(file: Option<PathBuf>) -> Self {
        let kept = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut words = kept.split_whitespace();
        let width = words.next().and_then(|w| w.parse::<f32>().ok()).filter(|w| w.is_finite());
        let folded = words.next() == Some("1");
        Self { width: width.map_or(WIDTH, |w| w.clamp(MIN, MAX)), folded, narrow: false, forced: None, file }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Err(e) = std::fs::write(file, format!("{} {}", self.width, u8::from(self.folded))) {
            eprintln!("ширина панели не запомнена: {e}");
        }
    }

    pub fn compact(&self) -> bool {
        if self.narrow { self.forced.unwrap_or(true) } else { self.folded }
    }

    /// Ширина самой панели.
    pub fn width(&self) -> f32 {
        if self.compact() { COMPACT } else { self.width }
    }

    /// Окно шириной `wide`.
    pub fn fit(&mut self, wide: f32) {
        let narrow = wide < NARROW;
        if narrow != self.narrow {
            (self.narrow, self.forced) = (narrow, None);
        }
    }

    pub fn toggle(&mut self) {
        if self.narrow {
            self.forced = Some(!self.compact());
        } else {
            self.folded = !self.folded;
            self.save();
        }
    }

    /// Край тянут: уже половины наименьшей ширины — значит, сжимают до значков.
    pub fn drag(&mut self, to: f32) {
        if (to < MIN / 2.) != self.compact() {
            self.toggle();
        }
        if !self.compact() {
            self.width = to.clamp(MIN, MAX);
        }
    }

    pub fn reset(&mut self) {
        (self.width, self.folded, self.forced) = (WIDTH, false, None);
        self.save();
    }
}
