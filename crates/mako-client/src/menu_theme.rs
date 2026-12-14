use mako_render::{Color, Ui, rgb, rgba};

use crate::widgets::Rect;

#[derive(Clone, Copy)]
pub struct Palette {
    pub panel: Color,
    pub scrim: Color,
    pub lobby: Color,
    pub lobby_hover: Color,
    pub border: Color,
    pub card: Color,
    pub card_hover: Color,
    pub well: Color,
    pub control: Color,
    pub control_hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub divider: Color,
    pub muted: Color,
    pub accent_text: Color,
    pub highlight: Color,
    pub hover_text: Color,
    pub brand: crate::brand::Colors,
}

fn blend(a: Color, b: Color, amount: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

impl Palette {
    pub fn new(accent: u32) -> Self {
        let accent = rgb(accent & 0xff_ffff);
        let white = rgb(0xffffff);
        Self {
            panel: rgba(0x130a0c, 0.72),
            scrim: rgba(0x0a0506, 0.55),
            lobby: rgb(0x0a0506),
            lobby_hover: rgb(0x33191c),
            border: rgba(0xffc8c8, 0.2),
            card: rgba(0xffc8c8, 0.055),
            card_hover: rgba(0xffc8c8, 0.12),
            well: rgba(0x000000, 0.28),
            control: rgba(0xffc8c8, 0.13),
            control_hover: rgba(0xffc8c8, 0.22),
            selected: rgba(0x2a1316, 1.0),
            accent,
            accent_soft: [accent[0], accent[1], accent[2], 0.16],
            divider: rgba(0xffc8c8, 0.1),
            muted: rgba(0xf4eae6, 0.72),
            accent_text: blend(accent, white, 0.25),
            highlight: rgb(0xf4eae6),
            hover_text: rgb(0xffffa0),
            brand: crate::brand::Colors::default(),
        }
    }

    pub fn panel(self, ui: &mut Ui, rect: Rect, radius: f32) {
        ui.rect(rect.x, rect.y, rect.w, rect.h, self.panel, radius);
        ui.stroke(rect.x, rect.y, rect.w, rect.h, self.border, radius, 0.7);
    }

    pub fn backdrop(self, ui: &mut Ui) {
        let (w, h) = ui.size();
        let [r, g, b, _] = self.panel;
        ui.rect(0.0, 0.0, w, h, [r, g, b, 1.0], 0.0);
    }
}
