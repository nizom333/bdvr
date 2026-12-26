//! Цвета, размеры и радиусы макета. Имена цветов — те же, что у переменных CSS в образце (`tokens.css`).
use gpui::{BoxShadow, Hsla, Rgba, WindowAppearance, point, px, rgb, rgba};

use crate::scheme::Tone;

macro_rules! colors {
    ($($name:ident: $light:expr, $dark:expr;)*) => {
        #[derive(Clone, Copy)]
        pub struct Theme {
            pub dark: bool,
            $(pub $name: Hsla,)*
        }

        impl Theme {
            pub fn new(dark: bool) -> Self {
                Self { dark, $($name: Hsla::from(if dark { $dark } else { $light }),)* }
            }
        }
    };
}

colors! {
    desk: rgb(0xa9b1c0), rgb(0x07080b);
    bar: rgba(0xeceef3d1), rgba(0x1e2128db);
    win: rgb(0xffffff), rgb(0x15181e);
    side: rgb(0xf2f3f6), rgb(0x1d2128);
    tile: rgb(0xf2f3f6), rgb(0x1f232b);
    tile2: rgb(0xe7e9ee), rgb(0x2a2f39);
    line: rgb(0xe2e4e9), rgb(0x2b303a);
    ink: rgb(0x14161c), rgb(0xf2f3f6);
    dim: rgb(0x585f6c), rgb(0xa7aebc);
    faint: rgb(0x8b919e), rgb(0x737a89);
    btn: rgb(0x14161c), rgb(0xf2f3f6);
    btnt: rgb(0xffffff), rgb(0x14161c);
    blue: rgb(0x2347f5), rgb(0x4666ff);
    bluet: rgb(0xffffff), rgb(0xffffff);
    bluesoft: rgb(0xe3e8ff), rgb(0x1c2547);
    bluetx: rgb(0x1d3cd9), rgb(0x9fb1ff);
    you: rgb(0xff6b1f), rgb(0xff7a35);
    yout: rgb(0x14161c), rgb(0x14161c);
    yousoft: rgb(0xffe3d3), rgb(0x44281a);
    youtx: rgb(0xa63c00), rgb(0xffac80);
    pop: rgb(0xffffff), rgb(0x20242c);
    menu: rgb(0xfbfbfd), rgb(0x262a33);
    seg: rgb(0xffffff), rgb(0x3a414e);
    hl: rgba(0x14161c13), rgba(0xf2f3f617);
    hl2: rgba(0x14161c21), rgba(0xf2f3f629);
    floor: rgb(0xffffff), rgb(0x2c323d);
    edge: rgb(0xd3d7df), rgb(0x0c0e12);
    stage: rgb(0xeceef3), rgb(0x1b1f26);
    live_edge: rgb(0x000000), rgb(0x7c828e);
    deep: rgba(0x262c3c33), rgba(0x00000080);
    // Смеси, которые образец считает на лету (`color-mix`).
    blue_ahead: rgb(0xd0d8fd), rgb(0x212a4a);
    ink_ahead: rgb(0xc9cacc), rgb(0x3b3e45);
    wash: rgba(0x14161c0b), rgba(0xf2f3f60b);
    far: rgb(0x3f434d), rgb(0x596070);
    wait: rgb(0xc4c8d1), rgb(0x6b7282);
}

/// Цвета вида экрана `bdvr` в настройках: фон и текст терминала и образцы темы «цвета терминала» с макета.
pub mod terminal {
    pub const BACK: u32 = 0x17191e;
    pub const INK: u32 = 0xd9dce3;
    /// По порядку `bdvr::theme::hexes`.
    pub const PLAIN: [u32; 8] = [0xc7b24a, 0x4fb3c4, 0x6db36a, 0xcf5b5b, 0x7fa7e8, 0x4a4f5a, 0x44474f, 0xeeeeee];
}

fn shadow(color: Rgba, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

impl Theme {
    pub fn of(appearance: WindowAppearance) -> Self {
        Self::new(matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark))
    }

    /// Тень меню и всплывающего (`--sh`).
    pub fn sh(&self) -> Vec<BoxShadow> {
        let (ring, far) = if self.dark { (0xffffff1f, 0x000000b3) } else { (0x14161c21, 0x14161c3d) };
        vec![shadow(rgba(ring), 0., 0., 0.5), shadow(rgba(far), 10., 30., -6.)]
    }

    /// Тень окна поверх окна (`--shw`).
    pub fn shw(&self) -> Vec<BoxShadow> {
        let (ring, far) = if self.dark { (0xffffff29, 0x000000e6) } else { (0x14161c33, 0x14161c80) };
        vec![shadow(rgba(ring), 0., 0., 0.5), shadow(rgba(far), 24., 70., -12.)]
    }

    /// Тень выбранного в переключателе и плитки шага (`--shs`).
    pub fn shs(&self) -> Vec<BoxShadow> {
        if self.dark {
            return vec![shadow(rgba(0x00000080), 0.5, 2., 0.)];
        }
        vec![shadow(rgba(0x14161c2e), 0.5, 2., 0.), shadow(rgba(0x14161c0d), 0., 0., 0.5)]
    }

    /// Фон кнопки под указателем: `color-mix(ink 15%, win)`.
    pub fn hovered(&self, over: Hsla, share: f32) -> Hsla {
        over.blend(self.ink.opacity(share))
    }

    /// Цвет кубика и цифры на нём.
    pub fn cube(&self, tone: Tone) -> (Hsla, Hsla) {
        match tone {
            Tone::Agent => (self.blue, self.bluet),
            Tone::Program => (self.btn, self.btnt),
            Tone::You | Tone::Mine => (self.you, self.yout),
            Tone::Done | Tone::Far | Tone::Live => (self.far, self.bluet),
            Tone::Hold | Tone::Wait => (self.wait, self.ink),
        }
    }
}

/// Размеры и радиусы макета в точках.
pub mod size {
    pub const FONT: f32 = 13.;
    pub const LINE: f32 = 18.;
    pub const SMALL: f32 = 11.5;
    pub const SMALL_LINE: f32 = 15.;
    pub const TITLE: f32 = 15.;
    pub const HEAD: f32 = 16.;
    /// Заголовок посреди пустого окна.
    /// Название в форме новой задачи.
    pub const NAME: f32 = 21.;
    /// Название в строке быстрой задачи.
    pub const QUICK: f32 = 20.;
    pub const HERO: f32 = 23.;
    pub const HERO_LINE: f32 = 28.;

    pub const BUTTON: f32 = 28.;
    pub const BUTTON_SMALL: f32 = 24.;
    pub const BUTTON_LARGE: f32 = 32.;
    pub const SWITCH: (f32, f32) = (32., 19.);
    pub const KNOB: f32 = 15.;
    pub const SWITCH_SMALL: (f32, f32) = (26., 15.);
    pub const KNOB_SMALL: f32 = 11.;
    pub const STEP: f32 = 24.;
    pub const STEP_NOW: f32 = 27.;
    pub const BADGE: f32 = 18.;
    pub const SEGMENT: f32 = 5.;
    pub const PROGRESS: f32 = 3.;
    pub const SCROLL: f32 = 5.;

    pub const SIDE: f32 = 244.;
    pub const INSPECTOR: f32 = 328.;
}

pub mod radius {
    pub const WINDOW: f32 = 18.;
    /// Строка быстрой задачи.
    pub const QUICK: f32 = 16.;
    pub const PANEL: f32 = 13.;
    pub const BLOCK: f32 = 12.;
    /// Пояснение внизу настроек.
    pub const FOOT: f32 = 11.;
    pub const CARD: f32 = 10.;
    pub const GROUP: f32 = 9.;
    pub const BUTTON: f32 = 8.;
    pub const BUTTON_SMALL: f32 = 7.;
    pub const BADGE: f32 = 6.;
    /// Угол плитки, которым она касается соседней.
    pub const JOINT: f32 = 4.;
    pub const BAR: f32 = 1.5;
    pub const END: f32 = 3.;
}

/// Терминал сессии тёмный в обоих оформлениях; цвета — `colors.css` окна.
pub mod tty {
    pub const BACK: u32 = 0x14161c;
    pub const TEXT: u32 = 0xe8eaee;
    pub const DIM: u32 = 0x9ea6b4;
    /// Поле под строкой ввода — белый с этой долей.
    pub const FIELD: f32 = 0.08;
    pub const CURSOR: f32 = 0.45;
    pub const SELECTED: f32 = 0.22;
    pub const ANSI: [u32; 16] = [
        0x3a414e, 0xff7b72, 0x7ee787, 0xe3b341, 0x8ca2ff, 0xd2a8ff, 0x76e3ea, 0xc9ced8, 0x6e7687, 0xffa198, 0xa8f0ae,
        0xf2cc60, 0xaebcff, 0xe2c5ff, 0xb3f0ff, 0xffffff,
    ];
}
