use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_render::{Color, Ui, rgb, rgba};

use crate::chat::{Click, Hover, Span, Styled, Translations, linkify};
use crate::font::{BitmapFont, LINE};
use crate::game_options::{ChatVisibility, GameOptions};
use crate::text::{draw_spans, spans_width, with_alpha, wrap_spans, wrap_styled};
use crate::tooltip;
use crate::ui_style::ChatStyle;

const SLIDE: Duration = Duration::from_millis(140);
const STACK_WITHIN: Duration = Duration::from_secs(60);
const NOTE_COLOR: u32 = 0xaaaaaa;
const CHAT_SHOW: Duration = Duration::from_secs(10);
const BOTTOM_MARGIN: f32 = 28.0;
const TEXT_LEFT: f32 = 2.0;
const WHEEL_LINES: i32 = 7;
const HOVER_MIN_WIDTH: f32 = 200.0;
const TOOLTIP_BACKGROUND: u32 = 0x100010;
const TOOLTIP_BORDER_TOP: u32 = 0x5000ff;
const TOOLTIP_BORDER_BOTTOM: u32 = 0x28007f;
const SYSTEM_POSITION: i8 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatSettings {
    pub visibility: ChatVisibility,
    pub colors: bool,
    pub links: bool,
    pub links_prompt: bool,
    pub opacity: f32,
    pub scale: f32,
    pub width: f32,
    pub height_focused: f32,
    pub height_unfocused: f32,
    pub style: ChatStyle,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self {
            visibility: ChatVisibility::Shown,
            colors: true,
            links: true,
            links_prompt: true,
            opacity: 1.0,
            scale: 1.0,
            width: 1.0,
            height_focused: 1.0,
            height_unfocused: 0.44366196,
            style: ChatStyle::default(),
        }
    }
}

impl ChatSettings {
    pub fn new(options: &GameOptions, style: ChatStyle) -> Self {
        Self {
            style,
            visibility: options.chat_visibility,
            colors: options.chat_colors,
            links: options.chat_links,
            links_prompt: options.chat_links_prompt,
            opacity: options.chat_opacity,
            scale: options.chat_scale,
            width: options.chat_width,
            height_focused: options.chat_height_focused,
            height_unfocused: options.chat_height_unfocused,
        }
    }

    pub fn width_px(&self) -> f32 {
        (self.width * 280.0 + 40.0).floor()
    }

    pub fn wrap_width(&self) -> f32 {
        if self.scale > 0.0 {
            (self.width_px() / self.scale).floor()
        } else {
            self.width_px()
        }
    }

    pub fn height_px(&self, focused: bool) -> f32 {
        let h = if focused {
            self.height_focused
        } else {
            self.height_unfocused
        };
        (h * 160.0 + 20.0).floor()
    }

    pub fn line_count(&self, focused: bool) -> usize {
        (self.height_px(focused) / LINE).floor() as usize
    }

    fn opacity_factor(&self) -> f32 {
        self.opacity * 0.9 + 0.1
    }
}

struct Message {
    pieces: Vec<Styled>,
    position: i8,
    at: Instant,
    clock: Option<String>,
    repeats: u32,
}

fn note(text: String) -> Styled {
    Styled {
        span: Span {
            text,
            color: rgb(NOTE_COLOR),
            format: Default::default(),
        },
        click: None,
        hover: None,
    }
}

impl Message {
    fn shown(&self) -> Vec<Styled> {
        let clock = self.clock.as_ref().map(|clock| note(format!("[{clock}] ")));
        let counter = (self.repeats > 1).then(|| note(format!(" (x{})", self.repeats)));
        clock
            .into_iter()
            .chain(self.pieces.iter().cloned())
            .chain(counter)
            .collect()
    }
}

struct ChatLine {
    pieces: Vec<Styled>,
    position: i8,
    at: Instant,
}

#[derive(Default)]
pub struct ChatView {
    messages: VecDeque<Message>,
    lines: VecDeque<ChatLine>,
    scroll: usize,
    settings: ChatSettings,
    newest: Option<Instant>,
}

fn clock_text() -> String {
    let now = jiff::Zoned::now().time();
    format!("{:02}:{:02}", now.hour(), now.minute())
}

fn bottom_of(height: f32) -> f32 {
    height - BOTTOM_MARGIN
}

impl ChatView {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    #[cfg(test)]
    pub fn message_texts(&self) -> Vec<String> {
        self.messages
            .iter()
            .map(|message| {
                message
                    .pieces
                    .iter()
                    .map(|p| p.span.text.as_str())
                    .collect()
            })
            .collect()
    }

    #[cfg(test)]
    pub fn scroll_position(&self) -> usize {
        self.scroll
    }

    pub fn set_settings(&mut self, font: &BitmapFont, settings: ChatSettings) {
        let rewrap = settings.width != self.settings.width
            || settings.scale != self.settings.scale
            || settings.links != self.settings.links;
        self.settings = settings;
        if rewrap {
            self.rebuild(font);
        }
    }

    pub fn links_prompt(&self) -> bool {
        self.settings.links_prompt
    }

    pub fn can_send(&self, text: &str) -> bool {
        match self.settings.visibility {
            ChatVisibility::Shown => true,
            ChatVisibility::CommandsOnly => text.starts_with('/'),
            ChatVisibility::Hidden => false,
        }
    }

    pub fn push(&mut self, font: &BitmapFont, pieces: &[Styled], position: i8, now: Instant) {
        if pieces.is_empty() {
            return;
        }
        let style = self.settings.style;
        let clock = style.timestamps.then(clock_text);
        if style.stack
            && let Some(last) = self.messages.back_mut()
            && last.position == position
            && now.saturating_duration_since(last.at) < STACK_WITHIN
            && last.pieces == pieces
        {
            last.repeats += 1;
            last.at = now;
            last.clock = clock.or(last.clock.take());
            self.rebuild(font);
            return;
        }
        let message = Message {
            pieces: pieces.to_vec(),
            position,
            at: now,
            clock,
            repeats: 1,
        };
        let wrapped = self.wrap_message(font, &message.shown(), position, now);
        self.messages.push_back(message);
        while self.messages.len() > style.keep {
            self.messages.pop_front();
        }
        let added = wrapped.len();
        self.lines.extend(wrapped);
        if self.scroll > 0 {
            self.scroll += added;
        }
        while self.lines.len() > style.keep {
            self.lines.pop_front();
        }
        self.newest = Some(now);
        self.clamp_scroll();
    }

    fn wrap_message(
        &self,
        font: &BitmapFont,
        pieces: &[Styled],
        position: i8,
        at: Instant,
    ) -> Vec<ChatLine> {
        let linked = if self.settings.links {
            linkify(pieces)
        } else {
            pieces.to_vec()
        };
        wrap_styled(
            font,
            &linked,
            self.settings.wrap_width(),
            font.char_advance(' '),
        )
        .into_iter()
        .map(|pieces| ChatLine {
            pieces,
            position,
            at,
        })
        .collect()
    }

    pub fn replace_where(
        &mut self,
        font: &BitmapFont,
        matches: impl Fn(&Click) -> bool,
        pieces: &[Styled],
    ) {
        let mut changed = false;
        for message in &mut self.messages {
            if message
                .pieces
                .iter()
                .any(|piece| piece.click.as_deref().is_some_and(&matches))
            {
                message.pieces = pieces.to_vec();
                changed = true;
            }
        }
        if changed {
            self.rebuild(font);
        }
    }

    fn rebuild(&mut self, font: &BitmapFont) {
        let mut lines = VecDeque::new();
        for message in &self.messages {
            lines.extend(self.wrap_message(font, &message.shown(), message.position, message.at));
        }
        while lines.len() > self.settings.style.keep {
            lines.pop_front();
        }
        self.lines = lines;
        self.clamp_scroll();
    }

    fn clamp_scroll(&mut self) {
        let visible = self.visible_lines().count();
        let most = visible.saturating_sub(self.settings.line_count(true));
        self.scroll = self.scroll.min(most);
    }

    pub fn scroll_by(&mut self, delta: i32) {
        let target = self.scroll as i64 + i64::from(delta);
        self.scroll = target.max(0) as usize;
        self.clamp_scroll();
    }

    pub fn wheel(&mut self, notches: i32, shift: bool) {
        let step = notches.clamp(-1, 1);
        self.scroll_by(if shift { step } else { step * WHEEL_LINES });
    }

    pub fn page(&mut self, up: bool) {
        let step = self.settings.line_count(true).saturating_sub(1) as i32;
        self.scroll_by(if up { step } else { -step });
    }

    pub fn reset_scroll(&mut self) {
        self.scroll = 0;
    }

    fn fade(line: &ChatLine, open: bool, now: Instant) -> Option<f32> {
        if open {
            return Some(1.0);
        }
        let age = now.saturating_duration_since(line.at);
        if age >= CHAT_SHOW {
            return None;
        }
        let t = (CHAT_SHOW - age).as_secs_f32().clamp(0.0, 1.0);
        Some(t * t)
    }

    fn line_alpha(&self, line: &ChatLine, open: bool, now: Instant) -> Option<f32> {
        let fade = Self::fade(line, open, now)?;
        let alpha = fade * self.settings.opacity_factor();
        if alpha * 255.0 <= 3.0 {
            None
        } else {
            Some(alpha)
        }
    }

    fn display_color(&self, color: Color) -> Color {
        if self.settings.colors {
            color
        } else {
            rgb(0xffffff)
        }
    }

    fn visible_lines(&self) -> impl DoubleEndedIterator<Item = &ChatLine> + '_ {
        let visibility = self.settings.visibility;
        self.lines.iter().filter(move |line| match visibility {
            ChatVisibility::Shown => true,
            ChatVisibility::CommandsOnly => line.position == SYSTEM_POSITION,
            ChatVisibility::Hidden => false,
        })
    }

    fn slide(&self, scroll: usize, now: Instant) -> f32 {
        let Some(newest) = self
            .newest
            .filter(|_| self.settings.style.smooth && scroll == 0)
        else {
            return 0.0;
        };
        let age = now.saturating_duration_since(newest);
        let left = 1.0 - (age.as_secs_f32() / SLIDE.as_secs_f32()).min(1.0);
        left * left
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont, open: bool, now: Instant) {
        let (_, h) = ui.size();
        let scale = self.settings.scale;
        let limit = self.settings.line_count(open);
        let scroll = if open { self.scroll } else { 0 };
        let bottom = bottom_of(h);
        let width = self.settings.width_px();
        let slide = self.slide(scroll, now) * LINE * scale;
        let background = self.settings.style.background;
        let rows = self.visible_lines().rev().skip(scroll).take(limit);
        for (i, line) in rows.enumerate() {
            let Some(alpha) = self.line_alpha(line, open, now) else {
                continue;
            };
            let y = bottom - (i + 1) as f32 * LINE * scale + slide;
            ui.rect(
                TEXT_LEFT,
                y,
                (width + 4.0) * scale,
                LINE * scale,
                rgba(0, (0.5 * background).min(1.0) * alpha),
                0.0,
            );
            let mut pen = TEXT_LEFT;
            for piece in &line.pieces {
                pen += font.draw_styled(
                    ui,
                    (pen, y + scale),
                    &piece.span.text,
                    with_alpha(self.display_color(piece.span.color), alpha),
                    scale,
                    true,
                    piece.span.format,
                );
            }
        }
    }

    pub fn piece_at(&self, font: &BitmapFont, (x, y): (f32, f32), height: f32) -> Option<&Styled> {
        let scale = self.settings.scale;
        if scale <= 0.0 {
            return None;
        }
        let bottom = bottom_of(height);
        if y >= bottom || x < TEXT_LEFT {
            return None;
        }
        let row = (((bottom - y) / (LINE * scale)).ceil() - 1.0).max(0.0) as usize;
        if row >= self.settings.line_count(true) {
            return None;
        }
        let line = self.visible_lines().rev().nth(self.scroll + row)?;
        let local_x = TEXT_LEFT + (x - TEXT_LEFT) / scale;
        let mut pen = TEXT_LEFT;
        for piece in &line.pieces {
            pen += font.width_styled(&piece.span.text, piece.span.format.bold);
            if local_x < pen {
                return Some(piece);
            }
        }
        None
    }

    pub fn click_at(
        &self,
        font: &BitmapFont,
        cursor: (f32, f32),
        height: f32,
    ) -> Option<Arc<Click>> {
        self.piece_at(font, cursor, height)
            .and_then(|piece| piece.click.clone())
    }

    pub fn draw_hover(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        cursor: (f32, f32),
        open: bool,
    ) {
        if !open {
            return;
        }
        let (_, h) = ui.size();
        let Some(piece) = self.piece_at(font, cursor, h) else {
            return;
        };
        let Some(hover) = &piece.hover else {
            return;
        };
        match hover.as_ref() {
            Hover::Text(text) => draw_tooltip(ui, font, text, cursor),
            Hover::Item(stack) => {
                let lines = tooltip::lines(stack, lang);
                tooltip::draw_lines(ui, font, &lines, cursor.0, cursor.1);
            }
        }
    }
}

pub fn draw_tooltip(ui: &mut Ui, font: &BitmapFont, text: &[Span], cursor: (f32, f32)) {
    draw_tooltip_with(ui, font, text, |screen_w, screen_h, width, height| {
        let mut x = cursor.0 + 12.0;
        let mut y = cursor.1 - 12.0;
        if x + width > screen_w {
            x -= 28.0 + width;
        }
        if y + height + 6.0 > screen_h {
            y = screen_h - height - 6.0;
        }
        (x, y)
    });
}

pub fn draw_tooltip_above(ui: &mut Ui, font: &BitmapFont, text: &[Span], target: (f32, f32, f32)) {
    draw_tooltip_with(ui, font, text, |screen_w, _, width, height| {
        let x = (target.0 + (target.2 - width) / 2.0).min(screen_w - width - 3.0);
        (x, target.1 - height - 10.0)
    });
}

fn draw_tooltip_with(
    ui: &mut Ui,
    font: &BitmapFont,
    text: &[Span],
    place: impl FnOnce(f32, f32, f32, f32) -> (f32, f32),
) {
    let (screen_w, screen_h) = ui.size();
    let lines = wrap_spans(font, text, (screen_w / 2.0).max(HOVER_MIN_WIDTH));
    let width = lines
        .iter()
        .map(|l| spans_width(font, l))
        .fold(0.0, f32::max);
    let height = lines.len() as f32 * LINE - 1.0;
    let (mut x, mut y) = place(screen_w, screen_h, width, height);
    x = x.max(4.0);
    y = y.max(4.0);
    ui.rect(
        x - 3.0,
        y - 4.0,
        width + 6.0,
        height + 8.0,
        rgba(TOOLTIP_BACKGROUND, 240.0 / 255.0),
        0.0,
    );
    ui.rect(
        x - 3.0,
        y - 4.0,
        width + 6.0,
        1.0,
        rgba(TOOLTIP_BORDER_TOP, 80.0 / 255.0),
        0.0,
    );
    ui.rect(
        x - 3.0,
        y + height + 3.0,
        width + 6.0,
        1.0,
        rgba(TOOLTIP_BORDER_BOTTOM, 80.0 / 255.0),
        0.0,
    );
    let rows = (height + 6.0) as i32;
    for row in 0..rows {
        let t = row as f32 / rows.max(1) as f32;
        let mix = |a: u32, b: u32, shift: u32| {
            let (a, b) = (((a >> shift) & 0xff) as f32, ((b >> shift) & 0xff) as f32);
            (a + (b - a) * t) as u32
        };
        let color = (mix(TOOLTIP_BORDER_TOP, TOOLTIP_BORDER_BOTTOM, 16) << 16)
            | (mix(TOOLTIP_BORDER_TOP, TOOLTIP_BORDER_BOTTOM, 8) << 8)
            | mix(TOOLTIP_BORDER_TOP, TOOLTIP_BORDER_BOTTOM, 0);
        let ry = y - 3.0 + row as f32;
        ui.rect(x - 3.0, ry, 1.0, 1.0, rgba(color, 80.0 / 255.0), 0.0);
        ui.rect(
            x + width + 2.0,
            ry,
            1.0,
            1.0,
            rgba(color, 80.0 / 255.0),
            0.0,
        );
    }
    for (i, line) in lines.iter().enumerate() {
        draw_spans(font, ui, (x, y + i as f32 * LINE), line, 1.0, true);
    }
}

#[cfg(test)]
mod tests {
    use mako_render::rgb;

    use super::*;
    use crate::chat;

    fn font() -> BitmapFont {
        BitmapFont::from_atlas(&[])
    }

    fn message(text: &str) -> Vec<Styled> {
        chat::parse_styled(
            &format!("{{\"text\":\"{text}\"}}"),
            &chat::Translations::default(),
        )
    }

    fn filled(count: usize) -> ChatView {
        let mut view = ChatView::default();
        let now = Instant::now();
        for i in 0..count {
            view.push(&font(), &message(&format!("m{i}")), 0, now);
        }
        view
    }

    #[test]
    fn long_messages_wrap_to_the_chat_width() {
        let mut view = ChatView::default();
        view.push(&font(), &message(&"word ".repeat(40)), 0, Instant::now());
        assert!(view.len() > 1);
        assert!(view.lines.iter().all(|l| {
            l.pieces
                .iter()
                .map(|p| font().width_styled(&p.span.text, p.span.format.bold))
                .sum::<f32>()
                <= ChatSettings::default().width_px()
        }));
    }

    #[test]
    fn history_keeps_one_hundred_display_lines() {
        let view = filled(250);
        assert_eq!(view.len(), crate::ui_style::VANILLA_CHAT_KEEP);
        assert_eq!(
            view.lines.back().map(|l| l.pieces[0].span.text.as_str()),
            Some("m249")
        );
    }

    #[test]
    fn scrolling_is_clamped_and_follows_new_lines() {
        let mut view = filled(50);
        view.wheel(1, false);
        assert_eq!(view.scroll_position(), 7);
        view.wheel(1, true);
        assert_eq!(view.scroll_position(), 8);
        view.wheel(-5, false);
        assert_eq!(view.scroll_position(), 1);
        view.page(true);
        assert_eq!(view.scroll_position(), 20);
        view.scroll_by(10_000);
        assert_eq!(
            view.scroll_position(),
            50 - ChatSettings::default().line_count(true)
        );
        view.scroll_by(i32::MIN);
        assert_eq!(view.scroll_position(), 0);
        view.scroll_by(3);
        view.push(&font(), &message("new"), 0, Instant::now());
        assert_eq!(view.scroll_position(), 4);
        view.reset_scroll();
        view.push(&font(), &message("newer"), 0, Instant::now());
        assert_eq!(view.scroll_position(), 0);
        let mut short = filled(5);
        short.scroll_by(3);
        assert_eq!(short.scroll_position(), 0);
    }

    #[test]
    fn a_message_with_a_matching_click_is_replaced_in_place() {
        let mut view = ChatView::default();
        let path = std::path::PathBuf::from("/shots/a.png");
        let action = Click::Screenshot(crate::screenshot_actions::Action::Delete, path.clone());
        let line = vec![Styled {
            span: Span {
                text: "[Delete]".into(),
                color: rgb(0xff5555),
                format: Default::default(),
            },
            click: Some(Arc::new(action)),
            hover: None,
        }];
        let now = Instant::now();
        view.push(&font(), &message("before"), 0, now);
        view.push(&font(), &line, 0, now);
        view.push(&font(), &message("after"), 0, now);
        view.replace_where(
            &font(),
            |click| matches!(click, Click::Screenshot(_, target) if *target == path),
            &message("Screenshot deleted"),
        );
        assert_eq!(view.len(), 3);
        assert_eq!(
            view.message_texts(),
            ["before", "Screenshot deleted", "after"]
        );
        view.replace_where(&font(), |_| true, &message("again"));
        assert_eq!(
            view.message_texts(),
            ["before", "Screenshot deleted", "after"]
        );
    }

    #[test]
    fn clicks_find_the_piece_under_the_cursor() {
        let mut view = ChatView::default();
        let pieces = chat::parse_styled(
            r#"[{"text":"ab"},{"text":"cd","clickEvent":{"action":"run_command","value":"/go"},"hoverEvent":{"action":"show_text","value":"tip"}}]"#,
            &chat::Translations::default(),
        );
        view.push(&font(), &pieces, 0, Instant::now());
        let height = 240.0;
        let row_y = bottom_of(height) - 4.0;
        let f = font();
        let two = f.width("ab");
        assert!(
            view.piece_at(&f, (TEXT_LEFT + 1.0, row_y), height)
                .unwrap()
                .click
                .is_none()
        );
        let hit = view.click_at(&f, (TEXT_LEFT + two + 1.0, row_y), height);
        assert_eq!(hit.as_deref(), Some(&Click::RunCommand("/go".into())));
        assert!(
            view.click_at(&f, (TEXT_LEFT + 200.0, row_y), height)
                .is_none()
        );
        assert!(
            view.click_at(&f, (TEXT_LEFT + two + 1.0, row_y - 20.0), height)
                .is_none()
        );
        assert!(view.click_at(&f, (1.0, row_y), height).is_none());
        assert!(
            view.click_at(&f, (10.0, bottom_of(height) + 1.0), height)
                .is_none()
        );
        assert!(
            view.piece_at(&f, (TEXT_LEFT + two + 1.0, row_y), height)
                .unwrap()
                .hover
                .is_some()
        );
    }

    #[test]
    fn closed_chat_hides_old_lines_and_open_chat_shows_them() {
        let mut view = ChatView::default();
        let old = Instant::now();
        view.push(&font(), &message("old"), 0, old);
        let later = old + Duration::from_secs(30);
        assert!(ChatView::fade(&view.lines[0], false, later).is_none());
        assert_eq!(ChatView::fade(&view.lines[0], true, later), Some(1.0));
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        view.draw(&mut ui, &font(), false, later);
        view.draw(&mut ui, &font(), true, later);
        view.draw_hover(
            &mut ui,
            &font(),
            &Translations::default(),
            (10.0, 10.0),
            true,
        );
    }

    #[test]
    fn tooltip_stays_on_screen() {
        let mut ui = Ui::new();
        ui.begin(400, 300, 1.0);
        let text = chat::legacy("§aLine one\nSecond line", rgb(0xffffff));
        draw_tooltip(&mut ui, &font(), &text, (390.0, 295.0));
        draw_tooltip(&mut ui, &font(), &text, (-50.0, -50.0));
    }

    #[test]
    fn item_hover_draws_over_open_chat_without_consuming_the_click() {
        let mut view = ChatView::default();
        let f = font();
        let lang = Translations::default();
        let pieces = chat::parse_styled(
            r#"{"text":"[Stone]","hoverEvent":{"action":"show_item","value":{"text":"{id:","extra":[{"text":"1,Count:1b,Damage:0s}"}]}},"clickEvent":{"action":"run_command","value":"/inspect"}}"#,
            &lang,
        );
        view.push(&f, &pieces, 0, Instant::now());
        let cursor = (4.0, bottom_of(240.0) - 4.0);
        let mut ui = Ui::new();
        ui.begin(400, 240, 1.0);
        view.draw_hover(&mut ui, &f, &lang, cursor, false);
        assert_eq!(ui.vertex_count(), 0);
        view.draw_hover(&mut ui, &f, &lang, cursor, true);
        assert!(ui.vertex_count() > 0);
        assert_eq!(
            view.click_at(&f, cursor, 240.0).as_deref(),
            Some(&Click::RunCommand("/inspect".into()))
        );
    }

    #[test]
    fn settings_default_to_vanilla_and_come_from_options() {
        let defaults = ChatSettings::default();
        assert_eq!(defaults.visibility, ChatVisibility::Shown);
        assert!(defaults.colors && defaults.links && defaults.links_prompt);
        assert_eq!(defaults.opacity, 1.0);
        assert_eq!(defaults.scale, 1.0);
        assert_eq!(defaults.width, 1.0);
        assert_eq!(defaults.height_focused, 1.0);
        assert_eq!(
            ChatSettings::new(&GameOptions::default(), ChatStyle::default()),
            defaults
        );

        let mut options = GameOptions::default();
        options.chat_visibility = ChatVisibility::Hidden;
        options.chat_colors = false;
        options.chat_links = false;
        options.chat_links_prompt = false;
        options.chat_opacity = 0.5;
        options.chat_scale = 0.75;
        options.chat_width = 0.5;
        options.chat_height_focused = 0.5;
        options.chat_height_unfocused = 0.25;
        let s = ChatSettings::new(&options, ChatStyle::default());
        assert_eq!(s.visibility, ChatVisibility::Hidden);
        assert!(!s.colors && !s.links && !s.links_prompt);
        assert_eq!(s.opacity, 0.5);
        assert_eq!(s.scale, 0.75);
        assert_eq!(s.width, 0.5);
        assert_eq!(s.height_focused, 0.5);
        assert_eq!(s.height_unfocused, 0.25);
    }

    #[test]
    fn geometry_formulas_at_defaults_and_extremes() {
        let d = ChatSettings::default();
        assert_eq!(d.width_px(), 320.0);
        assert_eq!(d.wrap_width(), 320.0);
        assert_eq!(d.height_px(true), 180.0);
        assert_eq!(d.height_px(false), 90.0);
        assert_eq!(d.line_count(true), 20);
        assert_eq!(d.line_count(false), 10);

        let min = ChatSettings {
            width: 0.0,
            height_focused: 0.0,
            height_unfocused: 0.0,
            ..d
        };
        assert_eq!(min.width_px(), 40.0);
        assert_eq!(min.height_px(true), 20.0);
        assert_eq!(min.line_count(true), 2);
        assert_eq!(min.line_count(false), 2);

        let scaled = ChatSettings { scale: 0.5, ..d };
        assert_eq!(scaled.width_px(), 320.0);
        assert_eq!(scaled.wrap_width(), 640.0);
        assert_eq!(scaled.line_count(true), 20);
    }

    #[test]
    fn width_change_rewraps_stored_messages() {
        let mut view = ChatView::default();
        let f = font();
        view.push(&f, &message(&"word ".repeat(40)), 0, Instant::now());
        let before = view.len();
        assert!(before > 1);
        let narrow = ChatSettings {
            width: 0.5,
            ..ChatSettings::default()
        };
        view.set_settings(&f, narrow);
        assert!(view.len() > before);
        let joined: String = view
            .lines
            .iter()
            .flat_map(|l| l.pieces.iter())
            .map(|p| p.span.text.as_str())
            .collect();
        assert_eq!(joined.matches("word").count(), 40);
        view.set_settings(&f, ChatSettings::default());
        assert_eq!(view.len(), before);
    }

    #[test]
    fn opacity_scales_alpha_and_hides_near_transparent_lines() {
        let d = ChatSettings::default();
        assert_eq!(d.opacity_factor(), 1.0);
        let half = ChatSettings { opacity: 0.5, ..d };
        assert!((half.opacity_factor() - 0.55).abs() < 1e-6);
        let zero = ChatSettings { opacity: 0.0, ..d };
        assert!((zero.opacity_factor() - 0.1).abs() < 1e-6);

        let view = ChatView::default();
        let at = Instant::now();
        let line = ChatLine {
            pieces: message("x"),
            position: 0,
            at,
        };
        assert_eq!(view.line_alpha(&line, true, at), Some(1.0));
        let later = at + Duration::from_millis(9900);
        assert!(view.line_alpha(&line, false, later).is_none());
    }

    #[test]
    fn colors_off_draws_white() {
        let mut view = ChatView::default();
        let red = rgb(0xff5555);
        assert_eq!(view.display_color(red), red);
        view.set_settings(
            &font(),
            ChatSettings {
                colors: false,
                ..ChatSettings::default()
            },
        );
        assert_eq!(view.display_color(red), rgb(0xffffff));
    }

    #[test]
    fn web_links_setting_controls_clickability() {
        let mut view = ChatView::default();
        let f = font();
        view.push(&f, &message("https://example.com"), 0, Instant::now());
        let height = 240.0;
        let row_y = bottom_of(height) - 4.0;
        let hit = view.click_at(&f, (TEXT_LEFT + 1.0, row_y), height);
        assert_eq!(
            hit.as_deref(),
            Some(&Click::OpenUrl("https://example.com".into()))
        );
        view.set_settings(
            &f,
            ChatSettings {
                links: false,
                ..ChatSettings::default()
            },
        );
        assert!(
            view.click_at(&f, (TEXT_LEFT + 1.0, row_y), height)
                .is_none()
        );
    }

    #[test]
    fn scale_changes_hit_positions_around_the_bottom_left_anchor() {
        let mut view = ChatView::default();
        let f = font();
        let pieces = chat::parse_styled(
            r#"[{"text":"ab"},{"text":"cd","clickEvent":{"action":"run_command","value":"/go"}}]"#,
            &chat::Translations::default(),
        );
        view.push(&f, &pieces, 0, Instant::now());
        view.set_settings(
            &f,
            ChatSettings {
                scale: 2.0,
                ..ChatSettings::default()
            },
        );
        let height = 240.0;
        let row_y = bottom_of(height) - 4.0;
        let two = f.width("ab");
        let hit = view.click_at(&f, (TEXT_LEFT + two * 2.0 + 1.0, row_y), height);
        assert_eq!(hit.as_deref(), Some(&Click::RunCommand("/go".into())));
        assert!(
            view.click_at(&f, (TEXT_LEFT + 1.0, row_y), height)
                .is_none()
        );
    }

    #[test]
    fn visibility_filters_lines_and_blocks_hit_tests() {
        let mut view = ChatView::default();
        let f = font();
        let now = Instant::now();
        view.push(&f, &message("player"), 0, now);
        view.push(&f, &message("system"), SYSTEM_POSITION, now);
        assert_eq!(view.visible_lines().count(), 2);
        view.set_settings(
            &f,
            ChatSettings {
                visibility: ChatVisibility::CommandsOnly,
                ..ChatSettings::default()
            },
        );
        assert_eq!(view.visible_lines().count(), 1);
        view.set_settings(
            &f,
            ChatSettings {
                visibility: ChatVisibility::Hidden,
                ..ChatSettings::default()
            },
        );
        assert_eq!(view.visible_lines().count(), 0);
        let mut ui = Ui::new();
        ui.begin(854, 480, 1.0);
        view.draw(&mut ui, &f, true, now);
        assert_eq!(ui.vertex_count(), 0);
        assert!(
            view.piece_at(&f, (TEXT_LEFT + 1.0, bottom_of(480.0) - 4.0), 480.0)
                .is_none()
        );
    }

    #[test]
    fn can_send_follows_visibility() {
        let mut view = ChatView::default();
        assert!(view.can_send("hello"));
        assert!(view.can_send("/help"));
        view.set_settings(
            &font(),
            ChatSettings {
                visibility: ChatVisibility::CommandsOnly,
                ..ChatSettings::default()
            },
        );
        assert!(!view.can_send("hello"));
        assert!(view.can_send("/help"));
        view.set_settings(
            &font(),
            ChatSettings {
                visibility: ChatVisibility::Hidden,
                ..ChatSettings::default()
            },
        );
        assert!(!view.can_send("hello"));
        assert!(!view.can_send("/help"));
    }

    #[test]
    fn links_prompt_getter_follows_settings() {
        let mut view = ChatView::default();
        assert!(view.links_prompt());
        view.set_settings(
            &font(),
            ChatSettings {
                links_prompt: false,
                ..ChatSettings::default()
            },
        );
        assert!(!view.links_prompt());
    }

    fn styled(style: ChatStyle) -> ChatView {
        let mut view = ChatView::default();
        view.set_settings(
            &font(),
            ChatSettings {
                style,
                ..ChatSettings::default()
            },
        );
        view
    }

    fn say(view: &mut ChatView, text: &str, at: Instant) {
        view.push(&font(), &[note(text.to_string())], 0, at);
    }

    fn shown(view: &ChatView) -> Vec<String> {
        view.lines
            .iter()
            .map(|line| line.pieces.iter().map(|p| p.span.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn repeats_are_stacked_only_when_the_mod_is_on() {
        let start = Instant::now();
        let mut plain = styled(ChatStyle::default());
        let mut stacked = styled(ChatStyle {
            stack: true,
            ..ChatStyle::default()
        });
        for view in [&mut plain, &mut stacked] {
            for text in ["a", "a", "a", "b", "a"] {
                say(view, text, start);
            }
        }
        assert_eq!(shown(&plain), ["a", "a", "a", "b", "a"]);
        assert_eq!(shown(&stacked), ["a (x3)", "b", "a"]);
        say(&mut stacked, "a", start + Duration::from_secs(61));
        assert_eq!(shown(&stacked), ["a (x3)", "b", "a", "a"]);
    }

    #[test]
    fn the_history_length_and_the_slide_follow_the_mod() {
        let start = Instant::now();
        let mut long = styled(ChatStyle {
            keep: 300,
            smooth: true,
            ..ChatStyle::default()
        });
        for i in 0..350 {
            say(&mut long, &i.to_string(), start);
        }
        assert_eq!(long.len(), 300);
        assert_eq!(long.slide(0, start), 1.0);
        assert_eq!(long.slide(1, start), 0.0);
        assert_eq!(long.slide(0, start + SLIDE), 0.0);
        let mut plain = styled(ChatStyle::default());
        say(&mut plain, "x", start);
        assert_eq!(plain.slide(0, start), 0.0);
    }

    #[test]
    fn timestamps_stand_in_front_of_new_messages() {
        let mut view = styled(ChatStyle {
            timestamps: true,
            ..ChatStyle::default()
        });
        say(&mut view, "hello", Instant::now());
        let line = &shown(&view)[0];
        assert!(line.starts_with('[') && line.ends_with("] hello"), "{line}");
        assert_eq!(view.message_texts(), ["hello"]);
    }
}
