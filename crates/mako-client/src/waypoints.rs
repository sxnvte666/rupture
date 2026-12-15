use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};
use mako_mods::{MAX_WAYPOINT_NAME, WAYPOINT_COLORS, Waypoint};
use mako_render::{Ui, rgb, rgba};
use winit::keyboard::KeyCode;

use crate::font::BitmapFont;
use crate::widgets::{self, BUTTON_H, Field, Rect};
use mako_inventory::text_edit::Clipboard;

const BEACON_HEIGHT: f32 = 256.0;
const NEAR_W: f32 = 0.05;
const ROW_H: f32 = 22.0;
const LIST_TOP: f32 = 88.0;
const PANEL_W: f32 = 300.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaypointAction {
    None,
    Add {
        name: String,
        color: u32,
    },
    Edit {
        index: usize,
        original: Waypoint,
        name: String,
        color: u32,
    },
    Toggle(usize),
    Delete(usize),
    Done,
}

pub type WaypointScope = (String, &'static str);

pub struct WaypointMenu {
    scope: WaypointScope,
    field: Field,
    color: u32,
    editing: Option<(usize, Waypoint)>,
    cursor: (f32, f32),
    scroll: usize,
}

impl WaypointMenu {
    pub fn new(scope: WaypointScope, suggested: &str, color: u32) -> Self {
        Self {
            scope,
            field: Field::new(suggested, MAX_WAYPOINT_NAME),
            color: color & 0xffffff,
            editing: None,
            cursor: (0.0, 0.0),
            scroll: 0,
        }
    }

    pub fn scope(&self) -> &WaypointScope {
        &self.scope
    }

    pub fn set_cursor(&mut self, cursor: (f32, f32)) {
        self.cursor = cursor;
    }

    pub fn type_text(&mut self, text: &str) {
        self.field.type_text(text);
    }

    pub fn backspace(&mut self) {
        self.field.backspace();
    }

    pub fn color(&self) -> u32 {
        self.color
    }

    fn next_color(&mut self) {
        let next = WAYPOINT_COLORS
            .iter()
            .position(|&c| c == self.color)
            .map_or(0, |i| (i + 1) % WAYPOINT_COLORS.len());
        self.color = WAYPOINT_COLORS[next];
    }

    pub fn reset(&mut self, suggested: &str, color: u32) {
        let scope = std::mem::take(&mut self.scope.0);
        *self = Self {
            cursor: self.cursor,
            scroll: self.scroll,
            ..Self::new((scope, self.scope.1), suggested, color)
        };
    }

    pub fn edit(&mut self, index: usize, waypoint: &Waypoint) {
        self.field = Field::new(&waypoint.name, MAX_WAYPOINT_NAME);
        self.color = waypoint.color;
        self.editing = Some((index, waypoint.clone()));
    }

    pub fn submit(&self) -> WaypointAction {
        let name = mako_mods::clean_waypoint_name(&self.field.text());
        let color = self.color;
        match &self.editing {
            _ if name.is_empty() => WaypointAction::None,
            Some((index, original)) => WaypointAction::Edit {
                index: *index,
                original: original.clone(),
                name,
                color,
            },
            None => WaypointAction::Add { name, color },
        }
    }

    pub fn edit_text(
        &mut self,
        code: KeyCode,
        ctrl: bool,
        shift: bool,
        clipboard: &mut dyn Clipboard,
    ) -> bool {
        self.field.press(code, ctrl, shift, clipboard)
    }

    pub fn key(
        &mut self,
        key: Option<KeyCode>,
        text: Option<&str>,
        repeat: bool,
    ) -> WaypointAction {
        match key {
            Some(KeyCode::Escape) => WaypointAction::Done,
            Some(KeyCode::Enter | KeyCode::NumpadEnter) if repeat => WaypointAction::None,
            Some(KeyCode::Enter | KeyCode::NumpadEnter) => self.submit(),
            Some(KeyCode::Backspace) => {
                self.backspace();
                WaypointAction::None
            }
            _ => {
                if let Some(text) = text {
                    self.type_text(text);
                }
                WaypointAction::None
            }
        }
    }

    pub fn wheel(&mut self, notches: i32, count: usize, size: (f32, f32)) {
        let max = count.saturating_sub(visible_rows(size));
        let next = self.scroll as i64 - i64::from(notches);
        self.scroll = next.clamp(0, max as i64) as usize;
    }

    pub fn press(&mut self, waypoints: &[Waypoint], size: (f32, f32)) -> WaypointAction {
        let layout = Layout::new(size);
        let count = waypoints.len();
        if layout.swatch.contains(self.cursor) {
            self.next_color();
            return WaypointAction::None;
        }
        if layout.add.contains(self.cursor) {
            return self.submit();
        }
        if layout.done.contains(self.cursor) {
            return WaypointAction::Done;
        }
        for row in 0..visible_rows(size).min(count.saturating_sub(self.scroll)) {
            let index = self.scroll + row;
            let (toggle, delete) = layout.row_buttons(row);
            if toggle.contains(self.cursor) {
                return WaypointAction::Toggle(index);
            }
            if delete.contains(self.cursor) {
                self.editing = None;
                return WaypointAction::Delete(index);
            }
            if layout.row_name(row).contains(self.cursor)
                && let Some(waypoint) = waypoints.get(index)
            {
                self.edit(index, waypoint);
                return WaypointAction::None;
            }
        }
        WaypointAction::None
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        waypoints: &[Waypoint],
        player: Option<(f64, f64, f64)>,
        blink: bool,
    ) {
        let size = ui.size();
        let layout = Layout::new(size);
        widgets::dim(ui);
        font.draw_centered(ui, size.0 / 2.0, 16.0, "Waypoints", rgb(0xffffff));
        self.field.draw(ui, font, layout.field, true, blink);
        let s = layout.swatch;
        ui.rect(
            s.x - 1.0,
            s.y - 1.0,
            s.w + 2.0,
            s.h + 2.0,
            rgb(0xa0a0a0),
            0.0,
        );
        ui.rect(s.x, s.y, s.w, s.h, rgb(self.color()), 0.0);
        let label = if self.editing.is_some() {
            "Save"
        } else {
            "Add here"
        };
        widgets::button(ui, font, layout.add, label, true, self.cursor);
        if waypoints.is_empty() {
            font.draw_centered(
                ui,
                size.0 / 2.0,
                LIST_TOP + 6.0,
                "No waypoints in this world yet.",
                rgb(0xa0a0a0),
            );
        }
        for (row, waypoint) in waypoints
            .iter()
            .skip(self.scroll)
            .take(visible_rows(size))
            .enumerate()
        {
            let y = LIST_TOP + row as f32 * ROW_H;
            let left = layout.left;
            if self.editing.as_ref().map(|(index, _)| *index) == Some(self.scroll + row) {
                let name = layout.row_name(row);
                ui.rect(name.x, name.y, name.w, name.h, rgba(0xffffff, 0.15), 0.0);
            }
            ui.rect(left, y + 4.0, 10.0, 10.0, rgb(waypoint.color), 0.0);
            let ink = if waypoint.visible { 0xffffff } else { 0x808080 };
            font.draw(ui, left + 14.0, y + 1.0, &waypoint.name, rgb(ink));
            let detail = match player {
                Some(at) => format!(
                    "{} {} {}  {}m",
                    waypoint.x,
                    waypoint.y,
                    waypoint.z,
                    waypoint.distance(at).round()
                ),
                None => format!("{} {} {}", waypoint.x, waypoint.y, waypoint.z),
            };
            font.draw(ui, left + 14.0, y + 11.0, &detail, rgb(0xa0a0a0));
            let (toggle, delete) = layout.row_buttons(row);
            let label = if waypoint.visible { "Hide" } else { "Show" };
            widgets::button(ui, font, toggle, label, true, self.cursor);
            widgets::button(ui, font, delete, "Delete", true, self.cursor);
        }
        widgets::button(ui, font, layout.done, "Done", true, self.cursor);
    }
}

struct Layout {
    left: f32,
    field: Rect,
    swatch: Rect,
    add: Rect,
    done: Rect,
}

impl Layout {
    fn new((width, height): (f32, f32)) -> Self {
        let left = ((width - PANEL_W) / 2.0).floor();
        Self {
            left,
            field: Rect::new(left, 36.0, PANEL_W - 30.0, 20.0),
            swatch: Rect::new(left + PANEL_W - 20.0, 36.0, 20.0, 20.0),
            add: Rect::new(left, 60.0, PANEL_W, BUTTON_H),
            done: Rect::new(
                ((width - 200.0) / 2.0).floor(),
                height - 28.0,
                200.0,
                BUTTON_H,
            ),
        }
    }

    fn row_name(&self, row: usize) -> Rect {
        let y = LIST_TOP + row as f32 * ROW_H;
        Rect::new(self.left, y, PANEL_W - 108.0, ROW_H - 2.0)
    }

    fn row_buttons(&self, row: usize) -> (Rect, Rect) {
        let y = LIST_TOP + row as f32 * ROW_H;
        let right = self.left + PANEL_W;
        (
            Rect::new(right - 104.0, y, 50.0, BUTTON_H),
            Rect::new(right - 50.0, y, 50.0, BUTTON_H),
        )
    }
}

fn visible_rows((_, height): (f32, f32)) -> usize {
    ((height - LIST_TOP - 34.0) / ROW_H).max(0.0) as usize
}

fn to_screen(clip: Vec4, (width, height): (f32, f32)) -> (f32, f32) {
    let ndc = clip.truncate() / clip.w;
    ((ndc.x + 1.0) * 0.5 * width, (1.0 - ndc.y) * 0.5 * height)
}

pub fn project(view_proj: Mat4, point: Vec3, screen: (f32, f32)) -> Option<(f32, f32)> {
    let clip = view_proj * point.extend(1.0);
    (clip.w > NEAR_W).then(|| to_screen(clip, screen))
}

pub fn project_segment(
    view_proj: Mat4,
    from: Vec3,
    to: Vec3,
    screen: (f32, f32),
) -> Option<((f32, f32), (f32, f32))> {
    let mut a = view_proj * from.extend(1.0);
    let mut b = view_proj * to.extend(1.0);
    if a.w <= NEAR_W && b.w <= NEAR_W {
        return None;
    }
    if a.w <= NEAR_W {
        a = a.lerp(b, (NEAR_W - a.w) / (b.w - a.w));
    } else if b.w <= NEAR_W {
        b = b.lerp(a, (NEAR_W - b.w) / (a.w - b.w));
    }
    Some((to_screen(a, screen), to_screen(b, screen)))
}

pub struct MarkerStyle {
    pub beacon: bool,
    pub distance: bool,
    pub max_distance: f64,
}

pub fn draw_markers(
    ui: &mut Ui,
    font: &BitmapFont,
    (view_proj, origin): (Mat4, IVec3),
    eye: DVec3,
    waypoints: &[Waypoint],
    style: &MarkerStyle,
) {
    let screen = ui.size();
    let at = (eye.x, eye.y, eye.z);
    let mut buffer = itoa::Buffer::new();
    for waypoint in waypoints.iter().filter(|w| w.visible) {
        let distance = waypoint.distance(at);
        if style.max_distance > 0.0 && distance > style.max_distance {
            continue;
        }
        // `view_proj` is camera-relative: positions go in relative to
        // `origin`, subtracted in f64 so markers hold still far from 0,0.
        let (x, y, z) = waypoint.center();
        let base = (DVec3::new(x, y - 0.5, z) - origin.as_dvec3()).as_vec3();
        if style.beacon
            && let Some((from, to)) =
                project_segment(view_proj, base, base + Vec3::Y * BEACON_HEIGHT, screen)
        {
            ui.line(from, to, 2.0, rgba(waypoint.color, 0.6));
        }
        let Some((sx, sy)) = project(view_proj, base + Vec3::Y * 1.5, screen) else {
            continue;
        };
        if sx < -100.0 || sy < -20.0 || sx > screen.0 + 100.0 || sy > screen.1 + 20.0 {
            continue;
        }
        let meters = distance.round().min(f64::from(u32::MAX)) as u32;
        let label = if style.distance {
            format!("{} [{}m]", waypoint.name, buffer.format(meters))
        } else {
            waypoint.name.clone()
        };
        let w = font.width(&label);
        ui.rect(
            sx - w / 2.0 - 2.0,
            sy - 1.0,
            w + 4.0,
            10.0,
            rgba(0, 0.4),
            0.0,
        );
        font.draw_centered(ui, sx, sy, &label, rgb(waypoint.color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f32, f32) = (400.0, 300.0);

    fn scope() -> WaypointScope {
        ("server:a:1".into(), "overworld")
    }

    fn looking_north() -> Mat4 {
        let proj = Mat4::perspective_rh(70f32.to_radians(), 4.0 / 3.0, 0.05, 1000.0);
        proj * Mat4::look_at_rh(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0), Vec3::Y)
    }

    #[test]
    fn a_point_straight_ahead_lands_in_the_centre() {
        let (x, y) = project(looking_north(), Vec3::new(0.0, 0.0, -10.0), SCREEN).unwrap();
        assert!((x - 200.0).abs() < 1e-3 && (y - 150.0).abs() < 1e-3);
        let (_, up) = project(looking_north(), Vec3::new(0.0, 2.0, -10.0), SCREEN).unwrap();
        assert!(up < 150.0);
        let (right, _) = project(looking_north(), Vec3::new(2.0, 0.0, -10.0), SCREEN).unwrap();
        assert!(right > 200.0);
    }

    #[test]
    fn points_behind_the_camera_are_not_drawn() {
        assert_eq!(
            project(looking_north(), Vec3::new(0.0, 0.0, 10.0), SCREEN),
            None
        );
        assert_eq!(
            project_segment(
                looking_north(),
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::new(0.0, 9.0, 5.0),
                SCREEN
            ),
            None
        );
    }

    #[test]
    fn a_segment_through_the_camera_plane_is_cut_at_the_near_plane() {
        let (from, to) = project_segment(
            looking_north(),
            Vec3::new(0.0, -1.0, 5.0),
            Vec3::new(0.0, -1.0, -10.0),
            SCREEN,
        )
        .unwrap();
        assert!(from.0.is_finite() && from.1.is_finite());
        assert!((to.0 - 200.0).abs() < 1e-3 && to.1 > 150.0);
        assert!(from.1 > to.1);
    }

    #[test]
    fn the_menu_adds_cycles_colours_and_ignores_empty_names() {
        let mut menu = WaypointMenu::new(scope(), "Waypoint 1", WAYPOINT_COLORS[2]);
        assert_eq!(menu.color(), WAYPOINT_COLORS[2]);
        let layout = Layout::new(SCREEN);
        menu.set_cursor((layout.swatch.x + 1.0, layout.swatch.y + 1.0));
        assert_eq!(menu.press(&[], SCREEN), WaypointAction::None);
        assert_eq!(menu.color(), WAYPOINT_COLORS[3]);
        menu.set_cursor((layout.add.x + 1.0, layout.add.y + 1.0));
        assert_eq!(
            menu.press(&[], SCREEN),
            WaypointAction::Add {
                name: "Waypoint 1".into(),
                color: WAYPOINT_COLORS[3]
            }
        );
        for _ in 0..20 {
            menu.backspace();
        }
        assert_eq!(menu.submit(), WaypointAction::None);
        menu.type_text("Base\n");
        assert!(matches!(menu.submit(), WaypointAction::Add { name, .. } if name == "Base"));
    }

    #[test]
    fn holding_enter_adds_only_once() {
        let mut menu = WaypointMenu::new(scope(), "Base", WAYPOINT_COLORS[0]);
        let enter = Some(KeyCode::Enter);
        assert!(matches!(
            menu.key(enter, None, false),
            WaypointAction::Add { .. }
        ));
        assert_eq!(menu.key(enter, None, true), WaypointAction::None);
        assert_eq!(
            menu.key(Some(KeyCode::NumpadEnter), None, true),
            WaypointAction::None
        );
        menu.key(Some(KeyCode::Backspace), None, true);
        menu.key(Some(KeyCode::KeyX), Some("x"), true);
        assert!(matches!(
            menu.key(enter, None, false),
            WaypointAction::Add { name, .. } if name == "Basx"
        ));
        assert_eq!(
            menu.key(Some(KeyCode::Escape), None, true),
            WaypointAction::Done
        );
    }

    #[test]
    fn row_buttons_address_the_scrolled_waypoint() {
        let mut menu = WaypointMenu::new(scope(), "a", 0);
        let rows = visible_rows(SCREEN);
        assert!(rows > 0);
        let list = points(rows + 2);
        menu.wheel(-3, rows + 2, SCREEN);
        assert_eq!(menu.scroll, 2);
        menu.wheel(5, rows + 2, SCREEN);
        assert_eq!(menu.scroll, 0);
        menu.wheel(-1, rows + 2, SCREEN);
        let (toggle, delete) = Layout::new(SCREEN).row_buttons(0);
        menu.set_cursor((toggle.x + 1.0, toggle.y + 1.0));
        assert_eq!(menu.press(&list, SCREEN), WaypointAction::Toggle(1));
        menu.set_cursor((delete.x + 1.0, delete.y + 1.0));
        assert_eq!(menu.press(&list, SCREEN), WaypointAction::Delete(1));
        assert_eq!(menu.press(&[], SCREEN), WaypointAction::None);
    }

    fn points(count: usize) -> Vec<Waypoint> {
        (0..count)
            .map(|i| Waypoint::new(&format!("P{i}"), (i as i32, 64, 0), WAYPOINT_COLORS[1]))
            .collect()
    }

    #[test]
    fn clicking_a_name_edits_that_waypoint() {
        let mut list = points(3);
        list[2].color = 0x123456;
        let mut menu = WaypointMenu::new(scope(), "Waypoint 4", WAYPOINT_COLORS[0]);
        let layout = Layout::new(SCREEN);
        let name = layout.row_name(2);
        menu.set_cursor((name.x + 20.0, name.y + 5.0));
        assert_eq!(menu.press(&list, SCREEN), WaypointAction::None);
        assert_eq!(menu.editing.as_ref().map(|(index, _)| *index), Some(2));
        assert_eq!(menu.color(), 0x123456);
        menu.type_text("x");
        menu.set_cursor((layout.swatch.x + 1.0, layout.swatch.y + 1.0));
        menu.press(&list, SCREEN);
        assert_eq!(menu.color(), WAYPOINT_COLORS[0]);
        assert_eq!(
            menu.submit(),
            WaypointAction::Edit {
                index: 2,
                original: list[2].clone(),
                name: "P2x".into(),
                color: WAYPOINT_COLORS[0]
            }
        );
        let (_, delete) = layout.row_buttons(0);
        menu.set_cursor((delete.x + 1.0, delete.y + 1.0));
        assert_eq!(menu.press(&list, SCREEN), WaypointAction::Delete(0));
        assert_eq!(menu.editing, None);
        assert!(matches!(menu.submit(), WaypointAction::Add { .. }));
        menu.reset("Waypoint 4", WAYPOINT_COLORS[0]);
        assert_eq!(menu.editing, None);
        assert_eq!(menu.scope(), &scope());
    }
}
