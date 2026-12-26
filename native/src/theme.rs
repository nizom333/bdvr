//! Цвета макета по смыслу: те же, что в `window/ui/templates/default/colors.css`.
use gpui::{Hsla, WindowAppearance, rgb, rgba};

use crate::scheme::Tone;

#[derive(Clone, Copy)]
pub struct Theme {
    pub page: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub wash: Hsla,
    pub select: Hsla,
    pub track: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub agent: Hsla,
    pub agent_soft: Hsla,
    pub program: Hsla,
    pub program_on: Hsla,
    pub program_soft: Hsla,
    pub you: Hsla,
    pub you_on: Hsla,
    pub you_soft: Hsla,
    pub stage: Hsla,
    pub floor: Hsla,
    pub edge: Hsla,
    pub far: Hsla,
    pub wait: Hsla,
}

impl Theme {
    pub fn of(appearance: WindowAppearance) -> Self {
        Self::new(matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark))
    }

    pub fn new(dark: bool) -> Self {
        match dark {
            true => Self {
                page: rgb(0x15181e).into(),
                panel: rgb(0x1d2128).into(),
                raised: rgb(0x3a414e).into(),
                wash: rgba(0xf2f3f60b).into(),
                select: rgba(0xf2f3f629).into(),
                track: rgba(0xf2f3f621).into(),
                line: rgb(0x3a414e).into(),
                text: rgb(0xf2f3f6).into(),
                dim: rgb(0xa7aebc).into(),
                agent: rgb(0x4666ff).into(),
                agent_soft: rgb(0x212a4a).into(),
                program: rgb(0xf2f3f6).into(),
                program_on: rgb(0x14161c).into(),
                program_soft: rgb(0x3b3e45).into(),
                you: rgb(0xff7a35).into(),
                you_on: rgb(0x14161c).into(),
                you_soft: rgb(0x44281a).into(),
                stage: rgb(0x1b1f26).into(),
                floor: rgb(0x2c323d).into(),
                edge: rgb(0x0c0e12).into(),
                far: rgb(0x596070).into(),
                wait: rgb(0x6b7282).into(),
            },
            false => Self {
                page: rgb(0xffffff).into(),
                panel: rgb(0xf2f3f6).into(),
                raised: rgb(0xffffff).into(),
                wash: rgba(0x14161c0b).into(),
                select: rgba(0x14161c21).into(),
                track: rgba(0x14161c21).into(),
                line: rgb(0xe2e4e9).into(),
                text: rgb(0x14161c).into(),
                dim: rgb(0x585f6c).into(),
                agent: rgb(0x2347f5).into(),
                agent_soft: rgb(0xd0d8fd).into(),
                program: rgb(0x14161c).into(),
                program_on: rgb(0xffffff).into(),
                program_soft: rgb(0xc9cacc).into(),
                you: rgb(0xff6b1f).into(),
                you_on: rgb(0x14161c).into(),
                you_soft: rgb(0xffe3d3).into(),
                stage: rgb(0xeceef3).into(),
                floor: rgb(0xffffff).into(),
                edge: rgb(0xd3d7df).into(),
                far: rgb(0x3f434d).into(),
                wait: rgb(0xc4c8d1).into(),
            },
        }
    }

    /// Цвет кубика и цифры на нём.
    pub fn cube(&self, tone: Tone) -> (Hsla, Hsla) {
        match tone {
            Tone::Agent => (self.agent, rgb(0xffffff).into()),
            Tone::Program => (self.program, self.program_on),
            Tone::You | Tone::Mine => (self.you, self.you_on),
            Tone::Done => (self.far, rgb(0xffffff).into()),
            Tone::Hold | Tone::Wait => (self.wait, self.text),
        }
    }
}
