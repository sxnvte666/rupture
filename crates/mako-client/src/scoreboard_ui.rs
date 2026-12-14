use std::cmp::Ordering;
use std::sync::OnceLock;

use mako_mods::Placement;
use mako_render::{Ui, rgb, rgba};
use mako_world::scoreboard::{
    ObjectiveKind, ObjectiveMode, SLOT_LIST, SLOT_SIDEBAR, SLOT_TEAM_FIRST, Scoreboard,
};
use mako_world::{PlayerInfo, PlayerList, SkinModel};
use rustc_hash::FxHashMap;

use crate::chat::{self, Format, Span};
use crate::font::{BitmapFont, LINE};
use crate::heads;
use crate::hud::icon;
use crate::hud_mods::element_rect;
use crate::server_ui::mask_spans;
use crate::text::{draw_spans, spans_width, wrap_spans};
use crate::ui_style::{BoardStyle, TabStyle};
use crate::widgets::Rect;

const WHITE: u32 = 0xffffff;
const RED: u32 = 0xff5555;
const YELLOW: u32 = 0xffff55;
const SIDEBAR_MARGIN: f32 = 3.0;
const TAB_MAX_ROWS: usize = 20;
const TAB_MAX_PLAYERS: usize = 80;
const TAB_COLUMN_GAP: f32 = 5.0;
const TAB_HEARTS_WIDTH: f32 = 90.0;
const TAB_FRAME: f32 = 14.0;
const PING_NUMBER_WIDTH: f32 = 14.0;
const SPECTATOR_ALPHA: f32 = 144.0 / 255.0;
const GAMEMODE_SPECTATOR: i32 = 3;

fn white() -> mako_render::Color {
    rgb(WHITE)
}

pub fn formatted_name(board: &Scoreboard, owner: &str) -> Vec<Span> {
    let mut text = String::new();
    board.format_name(owner, &mut text);
    chat::legacy(&text, white())
}

#[derive(Debug, Clone, PartialEq)]
struct SidebarLine {
    name: Vec<Span>,
    score: String,
    score_width: f32,
}

#[derive(Debug, Default)]
pub struct Sidebar {
    key: Option<(u64, Option<String>, Option<String>)>,
    lines: Vec<SidebarLine>,
    title: Vec<Span>,
    title_width: f32,
    width: f32,
    plain_width: f32,
}

pub fn sidebar_objective<'a>(board: &'a Scoreboard, local: &str) -> Option<&'a str> {
    if let Some((_, team)) = board.team_of(local)
        && team.color >= 0
        && let Some((name, _)) = board.objective_in_slot(SLOT_TEAM_FIRST + team.color)
    {
        return Some(name);
    }
    board.objective_in_slot(SLOT_SIDEBAR).map(|(name, _)| name)
}

impl Sidebar {
    pub fn preview(font: &BitmapFont) -> &'static Self {
        static SAMPLE: OnceLock<Sidebar> = OnceLock::new();
        SAMPLE.get_or_init(|| {
            let mut board = Scoreboard::default();
            board.apply_objective(
                "preview",
                ObjectiveMode::Create {
                    display_name: "Match stats".to_owned(),
                    kind: ObjectiveKind::Integer,
                },
            );
            board.set_display(SLOT_SIDEBAR, "preview");
            for (name, score) in [("Kills", 8), ("Wins", 4), ("Points", 24)] {
                board.set_score(name, "preview", score);
            }
            let mut sidebar = Self::default();
            sidebar.sync(&board, "", None, font);
            sidebar
        })
    }

    pub fn sync(&mut self, board: &Scoreboard, local: &str, nick: Option<&str>, font: &BitmapFont) {
        let objective = sidebar_objective(board, local);
        let key = (
            board.generation(),
            objective.map(str::to_owned),
            nick.map(str::to_owned),
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.lines.clear();
        self.title.clear();
        let Some(objective_name) = objective else {
            return;
        };
        let Some(objective) = board.objective(objective_name) else {
            return;
        };
        self.title = chat::legacy(&objective.display_name, white());
        self.title_width = spans_width(font, &self.title);
        let separator = font.width(": ");
        let mut scores = Vec::new();
        board.sidebar_scores(objective_name, &mut scores);
        self.width = self.title_width;
        self.plain_width = self.title_width;
        for (owner, value) in scores {
            let mut name = formatted_name(board, owner);
            mask_spans(&mut name, local, nick);
            let name_width = spans_width(font, &name);
            let score = value.to_string();
            let score_width = font.width(&score);
            self.width = self.width.max(name_width + separator + score_width);
            self.plain_width = self.plain_width.max(name_width);
            self.lines.push(SidebarLine {
                name,
                score,
                score_width,
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    fn text_width(&self, style: BoardStyle) -> f32 {
        if style.numbers {
            self.width
        } else {
            self.plain_width
        }
    }

    pub fn size(&self, style: BoardStyle) -> Option<(f32, f32)> {
        (!self.is_empty() && !style.hidden).then(|| {
            (
                self.text_width(style) + 4.0,
                (self.lines.len() as f32 + 1.0) * LINE + 1.0,
            )
        })
    }

    fn default_scale(&self, style: BoardStyle, height: f32) -> f32 {
        let rows = self.lines.len() as f32 * LINE;
        let reach = (rows - (rows / 3.0).floor() + LINE + 1.0) * 2.0;
        fitted(style.scale, height / reach)
    }

    fn default_origin(&self, (w, h): (f32, f32), style: BoardStyle) -> (f32, f32) {
        let (w, h) = (w.ceil(), h.ceil());
        let rows = self.lines.len() as f32 * LINE;
        let bottom = (h / 2.0).floor() + (rows / 3.0).floor() + (h * style.offset).round();
        let left = if style.left {
            SIDEBAR_MARGIN
        } else {
            w - self.text_width(style) - SIDEBAR_MARGIN
        };
        (left, bottom)
    }

    pub fn layout(
        &self,
        screen: (f32, f32),
        style: BoardStyle,
        placement: Option<Placement>,
    ) -> Option<(Rect, f32)> {
        let size = self.size(style)?;
        if let Some(placement) = placement {
            return Some((element_rect(placement, size, screen), placement.scale));
        }
        let scale = self.default_scale(style, screen.1);
        let (left, bottom) = self.default_origin((screen.0 / scale, screen.1 / scale), style);
        let rect = Rect {
            x: (left - 2.0) * scale,
            y: (bottom - size.1) * scale,
            w: size.0 * scale,
            h: size.1 * scale,
        };
        Some((rect, scale))
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        style: BoardStyle,
        placement: Option<Placement>,
    ) {
        if let Some(placement) = placement {
            if let Some((rect, scale)) = self.layout(ui.size(), style, Some(placement)) {
                self.draw_positioned(ui, font, style, rect, scale);
            }
            return;
        }
        if self.is_empty() || style.hidden {
            return;
        }
        let base = ui.scale();
        let scale = self.default_scale(style, ui.size().1);
        ui.set_scale(base * scale);
        let origin = self.default_origin(ui.size(), style);
        self.draw_at(ui, font, style, origin);
        ui.set_scale(base);
    }

    pub fn draw_positioned(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        style: BoardStyle,
        rect: Rect,
        scale: f32,
    ) {
        let Some((_, height)) = self.size(style) else {
            return;
        };
        let base = ui.scale();
        ui.set_scale(base * scale);
        self.draw_at(
            ui,
            font,
            style,
            (rect.x / scale + 2.0, rect.y / scale + height),
        );
        ui.set_scale(base);
    }

    fn draw_at(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        style: BoardStyle,
        (left, bottom): (f32, f32),
    ) {
        let count = self.lines.len();
        let width = self.text_width(style);
        let right = left + width + 2.0;
        let dark = |alpha: f32| rgba(0, (alpha / 255.0 * style.background).min(1.0));
        let row = dark(80.0);
        let head = dark(96.0);
        let shadow = style.shadow;
        for (index, line) in self.lines.iter().enumerate() {
            let y = bottom - (index + 1) as f32 * LINE;
            ui.rect(left - 2.0, y, right - left + 2.0, LINE, row, 0.0);
            draw_spans(font, ui, (left, y), &line.name, 1.0, shadow);
            if style.numbers {
                let score = [Span {
                    text: line.score.clone(),
                    color: rgb(RED),
                    format: Format::default(),
                }];
                draw_spans(font, ui, (right - line.score_width, y), &score, 1.0, shadow);
            }
            if index + 1 == count {
                ui.rect(
                    left - 2.0,
                    y - LINE - 1.0,
                    right - left + 2.0,
                    LINE,
                    head,
                    0.0,
                );
                ui.rect(left - 2.0, y - 1.0, right - left + 2.0, 1.0, row, 0.0);
                let tx = left + (width / 2.0).floor() - (self.title_width / 2.0).floor();
                draw_spans(font, ui, (tx, y - LINE), &self.title, 1.0, shadow);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct TabEntry {
    name: Vec<Span>,
    spectator: bool,
    ping: i32,
    score: i32,
    model: SkinModel,
    skin_url: Option<String>,
    face: Option<u16>,
}

#[derive(Debug, Default)]
pub struct TabList {
    // vanilla only draws heads on encrypted connections, and online mode does not exist yet
    pub heads: bool,
    key: Option<(u64, u64, u64, i32, Option<String>)>,
    entries: Vec<TabEntry>,
    hearts: Option<bool>,
    max_name: f32,
    max_score: f32,
    header: Vec<Vec<Span>>,
    footer: Vec<Vec<Span>>,
}

fn compare(board: &Scoreboard, a: &PlayerInfo, b: &PlayerInfo) -> Ordering {
    let spectator = |p: &PlayerInfo| p.gamemode == GAMEMODE_SPECTATOR;
    let team = |p: &PlayerInfo| board.team_of(&p.name).map_or("", |(name, _)| name);
    spectator(a)
        .cmp(&spectator(b))
        .then_with(|| team(a).cmp(team(b)))
        .then_with(|| a.name.cmp(&b.name))
}

pub fn ping_icon(ping: i32) -> f32 {
    match ping {
        i32::MIN..=-1 => 5.0,
        0..=149 => 0.0,
        150..=299 => 1.0,
        300..=599 => 2.0,
        600..=999 => 3.0,
        _ => 4.0,
    }
}

fn fitted(wanted: f32, room: f32) -> f32 {
    if wanted <= 1.0 {
        wanted
    } else {
        wanted.min(room).max(1.0)
    }
}

pub(crate) fn ping_text(ping: i32) -> String {
    if ping < 0 {
        "--".to_string()
    } else {
        ping.min(9999).to_string()
    }
}

pub(crate) fn ping_color(ping: i32) -> u32 {
    match ping {
        0..=99 => 0x55ff55,
        100..=199 => YELLOW,
        200..=399 => 0xffaa00,
        _ => RED,
    }
}

pub fn columns(count: usize) -> (usize, usize) {
    let mut cols = 1;
    let mut rows = count;
    while rows > TAB_MAX_ROWS {
        cols += 1;
        rows = count.div_ceil(cols);
    }
    (cols, rows)
}

impl TabList {
    pub fn sync(
        &mut self,
        players: &PlayerList,
        board: &Scoreboard,
        mask: (&str, Option<&str>),
        header_footer: (u64, &[Span], &[Span]),
        width: f32,
        font: &BitmapFont,
    ) {
        let (local, nick) = mask;
        let key = (
            players.generation(),
            board.generation(),
            header_footer.0,
            width as i32,
            nick.map(str::to_owned),
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        let previous_faces: FxHashMap<_, _> = self
            .entries
            .iter()
            .filter_map(|entry| Some((entry.skin_url.as_ref()?.clone(), entry.face?)))
            .collect();
        let objective = board.objective_in_slot(SLOT_LIST);
        self.hearts = objective.map(|(_, o)| o.kind == ObjectiveKind::Hearts);
        let mut sorted: Vec<&PlayerInfo> = players.iter().collect();
        sorted.sort_by(|a, b| compare(board, a, b));
        self.entries.clear();
        self.max_name = 0.0;
        self.max_score = 0.0;
        for (index, info) in sorted.iter().enumerate() {
            let mut name = match &info.display_name {
                Some(json) => chat::parse(json, &chat::Translations::default()),
                None => formatted_name(board, &info.name),
            };
            mask_spans(&mut name, local, nick);
            let name_width = spans_width(font, &name);
            self.max_name = self.max_name.max(name_width);
            let score = objective
                .and_then(|(objective, _)| board.score(&info.name, objective))
                .unwrap_or(0);
            if objective.is_some() {
                let shown = font.width(&format!(" {score}"));
                self.max_score = self.max_score.max(shown);
            }
            if index < TAB_MAX_PLAYERS {
                let skin_url = info.textures.as_ref().and_then(|t| t.skin_url.clone());
                let face = skin_url
                    .as_ref()
                    .and_then(|url| previous_faces.get(url).copied());
                self.entries.push(TabEntry {
                    name,
                    spectator: info.gamemode == GAMEMODE_SPECTATOR,
                    ping: info.ping,
                    score,
                    model: info.skin_model(),
                    skin_url,
                    face,
                });
            }
        }
        let limit = (width - 50.0).max(1.0);
        self.header = wrap_spans(font, header_footer.1, limit);
        self.footer = wrap_spans(font, header_footer.2, limit);
        if header_footer.1.is_empty() {
            self.header.clear();
        }
        if header_footer.2.is_empty() {
            self.footer.clear();
        }
    }

    fn banner(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lines: &[Vec<Span>],
        y: &mut f32,
        (w, list_width): (f32, f32),
        background: f32,
    ) {
        if lines.is_empty() {
            return;
        }
        let widest = lines
            .iter()
            .map(|l| spans_width(font, l))
            .fold(list_width, f32::max);
        let half = (widest / 2.0).floor();
        ui.rect(
            (w / 2.0).floor() - half - 1.0,
            *y - 1.0,
            half * 2.0 + 2.0,
            lines.len() as f32 * LINE + 1.0,
            rgba(0, (0.5 * background).min(1.0)),
            0.0,
        );
        for line in lines {
            let lw = spans_width(font, line);
            draw_spans(
                font,
                ui,
                ((w / 2.0).floor() - (lw / 2.0).floor(), *y),
                line,
                1.0,
                true,
            );
            *y += LINE;
        }
    }

    pub fn resolve_faces(&mut self, mut slot_of: impl FnMut(&str) -> Option<u16>) {
        if !self.heads {
            return;
        }
        for entry in &mut self.entries {
            if let Some(slot) = entry.skin_url.as_deref().and_then(&mut slot_of) {
                entry.face = Some(slot);
            }
        }
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont, style: TabStyle) {
        let base = ui.scale();
        let (w, h) = ui.size();
        let rows = columns(self.entries.len()).1 + self.header.len() + self.footer.len();
        let tall = h / (rows as f32 * LINE + TAB_FRAME);
        let banners = self.header.iter().chain(&self.footer);
        let widest = banners
            .map(|line| spans_width(font, line))
            .fold(1.0, f32::max);
        let scale = fitted(style.scale, tall.min(w / (widest + 4.0)));
        if scale != 1.0 {
            ui.set_scale(base * scale);
        }
        self.draw_at(ui, font, style);
        ui.set_scale(base);
    }

    fn draw_at(&self, ui: &mut Ui, font: &BitmapFont, style: TabStyle) {
        let (w, _) = ui.size();
        let w = w.ceil();
        let ping_width = if style.ping_numbers {
            PING_NUMBER_WIDTH
        } else {
            0.0
        };
        let count = self.entries.len();
        let (cols, rows) = columns(count);
        let value_width = match self.hearts {
            Some(true) => TAB_HEARTS_WIDTH,
            Some(false) => self.max_score,
            None => 0.0,
        };
        let head_width = if self.heads { 9.0 } else { 0.0 };
        let cell = ((cols as f32 * (head_width + self.max_name + value_width + 13.0 + ping_width))
            .min(w - 50.0)
            / cols as f32)
            .floor();
        let total = cell * cols as f32 + (cols - 1) as f32 * TAB_COLUMN_GAP;
        let left = (w / 2.0).floor() - (total / 2.0).floor();
        let mut y = 10.0;
        if style.header && !self.header.is_empty() {
            self.banner(ui, font, &self.header, &mut y, (w, total), style.background);
            y += 1.0;
        }
        let half = (total / 2.0).floor();
        ui.rect(
            (w / 2.0).floor() - half - 1.0,
            y - 1.0,
            half * 2.0 + 2.0,
            rows as f32 * LINE + 1.0,
            rgba(0, (0.5 * style.background).min(1.0)),
            0.0,
        );
        for slot in 0..cols * rows {
            let (col, row) = (slot / rows, slot % rows);
            let x = left + col as f32 * cell + col as f32 * TAB_COLUMN_GAP;
            let cy = y + row as f32 * LINE;
            ui.rect(x, cy, cell, 8.0, rgba(0xffffff, 32.0 / 255.0), 0.0);
            let Some(entry) = self.entries.get(slot) else {
                continue;
            };
            if self.heads {
                heads::draw(ui, x, cy, entry.model, entry.face);
            }
            let tx = x + head_width;
            let alpha = if entry.spectator {
                SPECTATOR_ALPHA
            } else {
                1.0
            };
            draw_spans(font, ui, (tx, cy), &entry.name, alpha, true);
            if self.hearts.is_some() && !entry.spectator {
                let x1 = tx + self.max_name + 1.0;
                let x2 = x1 + value_width;
                if x2 - x1 > 5.0 {
                    self.draw_value(ui, font, entry.score, (x1, x2), cy);
                }
            }
            if style.ping_numbers {
                let text = [Span {
                    text: ping_text(entry.ping),
                    color: rgb(ping_color(entry.ping)),
                    format: Format::default(),
                }];
                let tw = spans_width(font, &text);
                draw_spans(font, ui, (x + cell - 1.0 - tw, cy), &text, 1.0, true);
                continue;
            }
            ui.sprite(
                x + cell - 11.0,
                cy,
                10.0,
                8.0,
                icon(0.0, 176.0 + ping_icon(entry.ping) * 8.0, 10.0, 8.0),
                white(),
            );
        }
        y += rows as f32 * LINE + 1.0;
        if style.footer {
            self.banner(ui, font, &self.footer, &mut y, (w, total), style.background);
        }
    }

    fn draw_value(&self, ui: &mut Ui, font: &BitmapFont, score: i32, (x1, x2): (f32, f32), y: f32) {
        if self.hearts == Some(true) {
            let filled = (score.max(0) as f32 / 2.0).ceil() as i32;
            let containers = filled.max(10);
            let step = ((x2 - x1 - 4.0) / containers as f32).min(9.0);
            if step > 3.0 {
                for index in 0..containers {
                    let hx = x1 + index as f32 * step;
                    ui.sprite(hx, y, 9.0, 9.0, icon(16.0, 0.0, 9.0, 9.0), white());
                    if index * 2 + 1 < score {
                        ui.sprite(hx, y, 9.0, 9.0, icon(52.0, 0.0, 9.0, 9.0), white());
                    } else if index * 2 + 1 == score {
                        ui.sprite(hx, y, 9.0, 9.0, icon(61.0, 0.0, 9.0, 9.0), white());
                    }
                }
            } else {
                let text = [Span {
                    text: format!("{}", score as f32 / 2.0),
                    color: white(),
                    format: Format::default(),
                }];
                let tw = spans_width(font, &text);
                draw_spans(font, ui, (x2 - tw, y), &text, 1.0, true);
            }
        } else {
            let text = [Span {
                text: score.to_string(),
                color: rgb(YELLOW),
                format: Format::default(),
            }];
            let tw = spans_width(font, &text);
            draw_spans(font, ui, (x2 - tw, y), &text, 1.0, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_world::PlayerListUpdate;
    use mako_world::scoreboard::{ObjectiveMode, TeamAction, TeamInfo};

    use super::*;

    fn font() -> BitmapFont {
        BitmapFont::from_atlas(&[])
    }

    fn board() -> Scoreboard {
        let mut board = Scoreboard::default();
        board.apply_objective(
            "side",
            ObjectiveMode::Create {
                display_name: "§eTitle".into(),
                kind: ObjectiveKind::Integer,
            },
        );
        board.set_display(SLOT_SIDEBAR, "side");
        board
    }

    fn info(uuid: u128, name: &str, gamemode: i32, ping: i32) -> PlayerInfo {
        PlayerInfo {
            uuid,
            name: name.into(),
            properties: Vec::new(),
            gamemode,
            ping,
            display_name: None,
            textures: None,
        }
    }

    #[test]
    fn a_bigger_size_never_pushes_the_list_off_the_screen() {
        assert_eq!(fitted(0.5, 0.1), 0.5);
        assert_eq!(fitted(1.0, 0.3), 1.0);
        assert_eq!(fitted(1.5, 1.2), 1.2);
        assert_eq!(fitted(1.5, 0.7), 1.0);
        assert_eq!(fitted(1.5, 9.0), 1.5);
    }

    #[test]
    fn sidebar_orders_formats_and_sizes_lines() {
        let mut board = board();
        board.set_score("alice", "side", 3);
        board.set_score("bob", "side", 9);
        board.apply_team(
            "t",
            TeamAction::Create {
                info: TeamInfo {
                    prefix: "§c[T] ".into(),
                    ..TeamInfo::default()
                },
                players: vec!["alice".into()],
            },
        );
        let mut sidebar = Sidebar::default();
        sidebar.sync(&board, "me", None, &font());
        assert_eq!(sidebar.lines.len(), 2);
        assert_eq!(chat::plain(&sidebar.lines[0].name), "[T] alice");
        assert_eq!(sidebar.lines[1].score, "9");
        assert_eq!(chat::plain(&sidebar.title), "Title");
        let longest = font().width("[T] alice") + font().width(": 3");
        assert!((sidebar.width - longest).abs() < 1e-3);
        let key = sidebar.key.clone();
        sidebar.sync(&board, "me", None, &font());
        assert_eq!(sidebar.key, key);
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        sidebar.draw(
            &mut ui,
            &font(),
            crate::ui_style::UiStyle::default().board,
            None,
        );
    }

    #[test]
    fn team_colour_slot_wins_over_the_plain_sidebar() {
        let mut board = board();
        board.apply_objective(
            "red",
            ObjectiveMode::Create {
                display_name: "Red".into(),
                kind: ObjectiveKind::Integer,
            },
        );
        board.set_display(SLOT_TEAM_FIRST + 12, "red");
        board.apply_team(
            "t",
            TeamAction::Create {
                info: TeamInfo {
                    color: 12,
                    ..TeamInfo::default()
                },
                players: vec!["me".into()],
            },
        );
        assert_eq!(sidebar_objective(&board, "me"), Some("red"));
        assert_eq!(sidebar_objective(&board, "you"), Some("side"));
    }

    #[test]
    fn empty_scoreboards_draw_nothing() {
        let mut sidebar = Sidebar::default();
        sidebar.sync(&Scoreboard::default(), "me", None, &font());
        assert!(sidebar.is_empty());
        let mut ui = Ui::new();
        ui.begin(800, 600, 2.0);
        sidebar.draw(
            &mut ui,
            &font(),
            crate::ui_style::UiStyle::default().board,
            None,
        );
        TabList::default().draw(&mut ui, &font(), crate::ui_style::UiStyle::default().tab);
    }

    #[test]
    fn tab_columns_follow_the_twenty_row_rule() {
        assert_eq!(columns(0), (1, 0));
        assert_eq!(columns(20), (1, 20));
        assert_eq!(columns(21), (2, 11));
        assert_eq!(columns(40), (2, 20));
        assert_eq!(columns(41), (3, 14));
        assert_eq!(columns(80), (4, 20));
    }

    #[test]
    fn ping_bars_use_vanilla_thresholds() {
        assert_eq!(ping_icon(-1), 5.0);
        assert_eq!(ping_icon(0), 0.0);
        assert_eq!(ping_icon(149), 0.0);
        assert_eq!(ping_icon(150), 1.0);
        assert_eq!(ping_icon(299), 1.0);
        assert_eq!(ping_icon(300), 2.0);
        assert_eq!(ping_icon(599), 2.0);
        assert_eq!(ping_icon(600), 3.0);
        assert_eq!(ping_icon(999), 3.0);
        assert_eq!(ping_icon(1000), 4.0);
    }

    #[test]
    fn tab_sorts_spectators_last_then_team_then_name() {
        let mut board = Scoreboard::default();
        board.apply_team(
            "b-team",
            TeamAction::Create {
                info: TeamInfo::default(),
                players: vec!["Zed".into()],
            },
        );
        board.apply_team(
            "a-team",
            TeamAction::Create {
                info: TeamInfo::default(),
                players: vec!["Yan".into()],
            },
        );
        let mut players = PlayerList::default();
        players.apply(PlayerListUpdate::Add(vec![
            info(1, "Amy", 0, 10),
            info(2, "Zed", 0, 10),
            info(3, "Yan", 0, 10),
            info(4, "Bob", 3, 10),
            info(5, "amy", 0, 10),
            info(6, "Cat", 1, 10),
        ]));
        let mut tab = TabList::default();
        tab.sync(
            &players,
            &board,
            ("me", None),
            (0, &[], &[]),
            427.0,
            &font(),
        );
        let names: Vec<_> = tab.entries.iter().map(|e| chat::plain(&e.name)).collect();
        assert_eq!(names, ["Amy", "Cat", "amy", "Yan", "Zed", "Bob"]);
        assert!(tab.entries[5].spectator);
    }

    #[test]
    fn tab_is_limited_to_eighty_but_measures_everyone() {
        let mut players = PlayerList::default();
        let many = (0..200u128)
            .map(|i| info(i, &format!("p{i:03}"), 0, 20))
            .collect();
        players.apply(PlayerListUpdate::Add(many));
        let mut board = Scoreboard::default();
        board.apply_objective(
            "ping",
            ObjectiveMode::Create {
                display_name: "Ping".into(),
                kind: ObjectiveKind::Integer,
            },
        );
        board.set_display(SLOT_LIST, "ping");
        board.set_score("p199", "ping", 12345);
        let header = chat::legacy("§6Welcome", white());
        let mut tab = TabList::default();
        tab.sync(
            &players,
            &board,
            ("me", None),
            (1, &header, &[]),
            427.0,
            &font(),
        );
        assert_eq!(tab.entries.len(), TAB_MAX_PLAYERS);
        assert!((tab.max_score - font().width(" 12345")).abs() < 1e-3);
        assert_eq!(tab.header.len(), 1);
        assert!(tab.footer.is_empty());
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        tab.draw(&mut ui, &font(), crate::ui_style::UiStyle::default().tab);
    }

    #[test]
    fn own_name_is_replaced_in_the_sidebar_and_tab_list() {
        let mut board = board();
        board.set_score("Me", "side", 4);
        let mut sidebar = Sidebar::default();
        sidebar.sync(&board, "Me", Some("§aYou"), &font());
        assert_eq!(chat::plain(&sidebar.lines[0].name), "You");
        let key = sidebar.key.clone();
        sidebar.sync(&board, "Me", Some("§aYou"), &font());
        assert_eq!(sidebar.key, key);
        sidebar.sync(&board, "Me", Some("Ghost"), &font());
        assert_eq!(chat::plain(&sidebar.lines[0].name), "Ghost");
        sidebar.sync(&board, "Me", None, &font());
        assert_eq!(chat::plain(&sidebar.lines[0].name), "Me");

        let mut players = PlayerList::default();
        players.apply(PlayerListUpdate::Add(vec![
            info(1, "Me", 0, 5),
            info(2, "Other", 0, 5),
        ]));
        let mut tab = TabList::default();
        tab.sync(
            &players,
            &board,
            ("Me", Some("You")),
            (0, &[], &[]),
            427.0,
            &font(),
        );
        assert_eq!(chat::plain(&tab.entries[0].name), "You");
        assert_eq!(chat::plain(&tab.entries[1].name), "Other");
        tab.sync(
            &players,
            &board,
            ("Me", None),
            (0, &[], &[]),
            427.0,
            &font(),
        );
        assert_eq!(chat::plain(&tab.entries[0].name), "Me");
    }

    #[test]
    fn display_names_replace_team_formatting_and_hearts_draw() {
        let mut players = PlayerList::default();
        let mut shown = info(1, "Real", 0, 5);
        shown.display_name = Some("{\"text\":\"Shown\",\"color\":\"red\"}".into());
        players.apply(PlayerListUpdate::Add(vec![
            shown,
            info(2, "Other", 3, 2000),
        ]));
        let mut board = Scoreboard::default();
        board.apply_objective(
            "hp",
            ObjectiveMode::Create {
                display_name: "hp".into(),
                kind: ObjectiveKind::Hearts,
            },
        );
        board.set_display(SLOT_LIST, "hp");
        board.set_score("Real", "hp", 7);
        let mut tab = TabList {
            heads: true,
            ..TabList::default()
        };
        tab.sync(
            &players,
            &board,
            ("me", None),
            (0, &[], &[]),
            427.0,
            &font(),
        );
        assert_eq!(chat::plain(&tab.entries[0].name), "Shown");
        assert_eq!(tab.hearts, Some(true));
        assert_eq!(tab.entries[0].score, 7);
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        tab.draw(&mut ui, &font(), crate::ui_style::UiStyle::default().tab);
    }
}
