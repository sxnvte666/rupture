use mako_render::{Color, Ui, Weight, rgb};

const BONE: u32 = 0xf4eae6;
const BLOOD: u32 = 0xb3121f;
const BLOOD_BRIGHT: u32 = 0xeb4552;
pub const MARK_ASPECT: f32 = 8.0 / 30.0;
const MARK_HEIGHT: f32 = 1.45;
const GAP: f32 = 0.5;
const TRACKING: f32 = 0.16;

#[derive(Clone, Copy)]
pub struct Colors {
    pub body: Color,
    pub shade: Color,
    pub word: Color,
}

impl Colors {
    pub fn flat(color: Color) -> Self {
        Self {
            body: color,
            shade: color,
            word: color,
        }
    }
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            body: rgb(BONE),
            shade: rgb(BLOOD),
            word: rgb(BLOOD_BRIGHT),
        }
    }
}

// The design's shard: an SVG path in a 32×32 box, x and y divided by its 30 px height.
const SHARD: &[(f32, f32)] = &[
    (4.0 / 30.0, 0.0),
    (7.5 / 30.0, 9.0 / 30.0),
    (3.0 / 30.0, 13.0 / 30.0),
    (8.0 / 30.0, 18.5 / 30.0),
    (4.0 / 30.0, 1.0),
    (0.5 / 30.0, 19.0 / 30.0),
    (5.0 / 30.0, 14.0 / 30.0),
    (0.0, 9.0 / 30.0),
];
const SHADOW: f32 = 0.04;

pub fn mark_lockup_height(size: f32) -> f32 {
    (size * MARK_HEIGHT).max(size * mako_render::ui::LINE_HEIGHT)
}

pub fn lockup_size(ui: &mut Ui, size: f32, name: bool) -> (f32, f32) {
    let mark_h = size * MARK_HEIGHT;
    let mut width = mark_h * MARK_ASPECT;
    if name {
        width += size * GAP + wordmark_width(ui, size);
    }
    (width, mark_h.max(ui.line_height(size)))
}

pub fn lockup(ui: &mut Ui, (x, y): (f32, f32), size: f32, name: bool, colors: Colors) -> f32 {
    let mark_h = size * MARK_HEIGHT;
    let line = ui.line_height(size);
    let middle = y + mark_h.max(line) / 2.0;
    let mark_w = mark(ui, (x, middle - mark_h / 2.0), mark_h, colors);
    if !name {
        return mark_w;
    }
    let text_x = x + mark_w + size * GAP;
    let at = Some((text_x, middle - line / 2.0));
    mark_w + size * GAP + wordmark(ui, at, size, colors, "")
}

fn wordmark_width(ui: &mut Ui, size: f32) -> f32 {
    wordmark(ui, None, size, Colors::default(), "")
}

fn wordmark(ui: &mut Ui, at: Option<(f32, f32)>, size: f32, colors: Colors, second: &str) -> f32 {
    let tracking = size * TRACKING;
    let space = ui.text_width(" ", size, Weight::Brand);
    let mut buf = [0u8; 4];
    let mut width = 0.0;
    for (index, (word, color)) in [("RUPTURE", colors.body), (second, colors.word)]
        .into_iter()
        .filter(|(word, _)| !word.is_empty())
        .enumerate()
    {
        if index > 0 {
            width += space + tracking;
        }
        for (i, c) in word.chars().enumerate() {
            if i > 0 {
                width += tracking;
            }
            let glyph = c.encode_utf8(&mut buf);
            if let Some((x, y)) = at {
                ui.text(x + width, y, glyph, size, Weight::Brand, color);
            }
            width += ui.text_width(glyph, size, Weight::Brand);
        }
    }
    width
}

pub fn mark(ui: &mut Ui, (x, y): (f32, f32), height: f32, colors: Colors) -> f32 {
    let scale = ui.scale().max(1.0);
    let step = 1.0 / scale;
    let y = (y * scale).round() / scale;
    fill(
        ui,
        SHARD,
        (x, y + height * SHADOW),
        height,
        step,
        colors.shade,
    );
    fill(ui, SHARD, (x, y), height, step, colors.word);
    height * MARK_ASPECT
}

fn fill(
    ui: &mut Ui,
    shape: &[(f32, f32)],
    (x, y): (f32, f32),
    height: f32,
    step: f32,
    color: Color,
) {
    let rows = (height / step).ceil() as usize;
    let mut crossings = [0.0f32; 32];
    for row in 0..rows {
        let top = row as f32 * step;
        let level = (top + step / 2.0) / height;
        let mut count = 0;
        for (i, &(ax, ay)) in shape.iter().enumerate() {
            let (bx, by) = shape[(i + 1) % shape.len()];
            if (ay <= level) != (by <= level) && count < crossings.len() {
                crossings[count] = ax + (level - ay) / (by - ay) * (bx - ax);
                count += 1;
            }
        }
        let hits = &mut crossings[..count];
        hits.sort_by(f32::total_cmp);
        for &[left, right] in hits.as_chunks::<2>().0 {
            ui.rect(
                x + left * height,
                y + top,
                (right - left) * height,
                step,
                color,
                0.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockup_width_matches_what_is_drawn() {
        let mut ui = Ui::new();
        ui.begin(1280, 720, 2.0);
        let (width, height) = lockup_size(&mut ui, 7.0, true);
        let drawn = lockup(&mut ui, (10.0, 10.0), 7.0, true, Colors::default());
        assert!((width - drawn).abs() < 0.01);
        assert!(height >= 7.0 * MARK_HEIGHT);
        let (mark_only, _) = lockup_size(&mut ui, 7.0, false);
        assert!(mark_only < width);
    }

    #[test]
    fn mark_shapes_are_closed_and_inside_the_box() {
        assert!(SHARD.len() >= 3);
        assert!(
            SHARD
                .iter()
                .all(|&(x, y)| (0.0..=MARK_ASPECT).contains(&x) && (0.0..=1.0).contains(&y))
        );
    }
}
