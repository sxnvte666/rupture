//! Client-side flight of 1.21.11 projectiles between server updates.
//!
//! The server sends a projectile's position only every few ticks, so the
//! client moves it on its own in between: gravity, drag, water drag and a
//! block trace, then blends in each server position over a few ticks. The
//! server stays the authority: it removes projectiles, says when an arrow or
//! trident is in the ground (entity metadata) and when a loyalty trident
//! flies back through blocks (the no-clip flag).
//!
//! Constants, all from the Minecraft Wiki (black-box documentation, no game
//! code):
//! - "Entity", motion table: arrows and tridents fall 0.05 blocks/tick² with
//!   drag 0.99 applied before gravity (terminal velocity 5.00 = 0.05 / 0.01);
//!   eggs, snowballs and ender pearls fall 0.03 with drag 0.99 and tick
//!   "acceleration, drag, position" since 1.21.2.
//! - "Arrow": velocity times 0.6 in water; a block hit moves the arrow 0.05
//!   blocks back from the hit point and it sticks (`inGround`).
//! - "Trident": a thrown trident does not slow down in water.
//! - "Java Edition protocol/Entity metadata": Abstract Arrow index 8 flags
//!   (0x01 critical, 0x02 no-clip, used by returning loyalty tridents),
//!   index 10 in ground.

use crate::aabb::Aabb;
use crate::collision::{BlockKind, CollisionWorld};
use crate::math::floor_double;
use crate::raycast::raycast_block_in;

const ARROW_GRAVITY: f64 = 0.05;
const THROWN_GRAVITY: f64 = 0.03;
/// Minecraft Wiki "Entity", motion table: thrown potions 0.05, bottle o' enchanting 0.07.
const POTION_GRAVITY: f64 = 0.05;
const EXPERIENCE_BOTTLE_GRAVITY: f64 = 0.07;
const DRAG: f32 = 0.99;
const ARROW_WATER_DRAG: f32 = 0.6;
/// Thrown items in water: the 1.8.9 recordings (`1.8.9-projectiles`,
/// `snowball_water`) measured 0.8; not re-measured on 1.21.11.
const THROWN_WATER_DRAG: f32 = 0.8;
const STICK_BACK_OFF: f64 = 0.05;
/// Ticks an arrow quivers after it sticks (the 1.8.9 recordings).
pub const SHAKE_TICKS: u32 = 7;
/// Ticks over which a server position is blended in.
const CORRECTION_TICKS: u32 = 3;
/// A server position further than this from ours is taken at once.
const SNAP_DISTANCE_SQ: f64 = 4.0 * 4.0;
/// Share of the turn towards the flight direction per tick (visual only).
const ROTATION_FOLLOW: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectileKind {
    /// Arrows and spectral arrows.
    Arrow,
    Trident,
    /// Snowballs, eggs and ender pearls: drawn as their item.
    Thrown,
    /// Splash and lingering potions (gravity 0.05).
    Potion,
    /// Bottle o' enchanting (gravity 0.07).
    ExperienceBottle,
}

impl ProjectileKind {
    /// The kind of an entity type id such as `minecraft:arrow`.
    pub fn of_entity(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
            "arrow" | "spectral_arrow" => Self::Arrow,
            "trident" => Self::Trident,
            "snowball" | "egg" | "ender_pearl" => Self::Thrown,
            "splash_potion" | "lingering_potion" => Self::Potion,
            "experience_bottle" => Self::ExperienceBottle,
            _ => return None,
        })
    }

    /// Drawn as its item sprite rather than a model.
    pub fn is_item(self) -> bool {
        matches!(self, Self::Thrown | Self::Potion | Self::ExperienceBottle)
    }

    fn gravity(self) -> f64 {
        match self {
            Self::Arrow | Self::Trident => ARROW_GRAVITY,
            Self::Thrown => THROWN_GRAVITY,
            Self::Potion => POTION_GRAVITY,
            Self::ExperienceBottle => EXPERIENCE_BOTTLE_GRAVITY,
        }
    }

    fn water_drag(self) -> f32 {
        match self {
            Self::Arrow => ARROW_WATER_DRAG,
            Self::Trident => DRAG,
            Self::Thrown | Self::Potion | Self::ExperienceBottle => THROWN_WATER_DRAG,
        }
    }

    /// Arrows and tridents stick in blocks; thrown items break on the
    /// server, so the client only stops them at the wall.
    pub fn sticks(self) -> bool {
        matches!(self, Self::Arrow | Self::Trident)
    }
}

/// What the server last said about a projectile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ServerState {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    /// Entity metadata "in ground" (arrows and tridents).
    pub in_ground: bool,
    /// Entity metadata no-clip flag (a returning loyalty trident).
    pub no_clip: bool,
}

impl ServerState {
    fn is_finite(&self) -> bool {
        self.position
            .iter()
            .chain(&self.velocity)
            .all(|v| v.is_finite())
    }
}

/// One projectile's interpolated pose for a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectilePose {
    pub position: [f64; 3],
    /// Degrees, `atan2(dx, dz)`: 0 flies towards +Z, 90 towards +X.
    pub yaw: f32,
    /// Degrees, positive flies up.
    pub pitch: f32,
    /// Remaining quiver ticks after sticking (fractional).
    pub shake: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projectile {
    kind: ProjectileKind,
    pos: [f64; 3],
    prev: [f64; 3],
    velocity: [f64; 3],
    yaw: f32,
    pitch: f32,
    prev_yaw: f32,
    prev_pitch: f32,
    /// Server position still to blend in, and the ticks left to do it.
    correction: [f64; 3],
    correction_ticks: u32,
    stuck: bool,
    /// A thrown item that reached a wall: it waits there for its removal.
    stopped: bool,
    no_clip: bool,
    shake: u32,
    seen: ServerState,
}

/// The flight direction of a velocity as yaw and pitch in degrees.
pub fn motion_angles(v: [f64; 3]) -> (f32, f32) {
    let horizontal = (v[0] * v[0] + v[2] * v[2]).sqrt();
    (
        v[0].atan2(v[2]).to_degrees() as f32,
        v[1].atan2(horizontal).to_degrees() as f32,
    )
}

/// `prev` moved by whole turns to within 180 degrees of `current`, so a
/// blend between them takes the short way round.
fn unwrap_towards(mut prev: f32, current: f32) -> f32 {
    while current - prev < -180.0 {
        prev -= 360.0;
    }
    while current - prev >= 180.0 {
        prev += 360.0;
    }
    prev
}

fn length_sq(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn in_water(world: &impl CollisionWorld, pos: [f64; 3]) -> bool {
    let physics = world.block_physics(
        floor_double(pos[0]),
        floor_double(pos[1]),
        floor_double(pos[2]),
    );
    matches!(
        physics.kind,
        BlockKind::Water | BlockKind::BubbleColumnUp | BlockKind::BubbleColumnDown
    )
}

impl Projectile {
    /// A projectile as the spawn packet places it. `yaw` and `pitch` are the
    /// spawn angles, used while it does not move (a stuck arrow coming into
    /// view).
    pub fn new(kind: ProjectileKind, server: ServerState, yaw: f32, pitch: f32) -> Self {
        let (yaw, pitch) = if length_sq(server.velocity) > 1e-12 {
            motion_angles(server.velocity)
        } else {
            (yaw, pitch)
        };
        Self {
            kind,
            pos: server.position,
            prev: server.position,
            velocity: server.velocity,
            yaw,
            pitch,
            prev_yaw: yaw,
            prev_pitch: pitch,
            correction: [0.0; 3],
            correction_ticks: 0,
            stuck: server.in_ground,
            stopped: false,
            no_clip: server.no_clip,
            shake: 0,
            seen: server,
        }
    }

    pub fn kind(&self) -> ProjectileKind {
        self.kind
    }

    pub fn position(&self) -> [f64; 3] {
        self.pos
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.velocity
    }

    pub fn is_stuck(&self) -> bool {
        self.stuck
    }

    /// Takes in what the server says now; only changes since the last call
    /// act. Call once per tick before [`Self::tick`].
    pub fn sync(&mut self, server: ServerState) {
        if !server.is_finite() {
            return;
        }
        let seen = self.seen;
        self.seen = server;
        if server.velocity != seen.velocity {
            self.velocity = server.velocity;
            if !server.in_ground && length_sq(server.velocity) > 1e-12 {
                self.stuck = false;
                self.stopped = false;
            }
        }
        if server.position != seen.position {
            let gap = [0, 1, 2].map(|i| server.position[i] - self.pos[i]);
            if length_sq(gap) > SNAP_DISTANCE_SQ {
                self.pos = server.position;
                self.prev = server.position;
                self.correction_ticks = 0;
            } else {
                self.correction = gap;
                self.correction_ticks = CORRECTION_TICKS;
            }
        }
        if server.in_ground != seen.in_ground {
            if server.in_ground {
                if !self.stuck && length_sq(self.velocity) > 1e-12 {
                    self.shake = SHAKE_TICKS;
                }
                self.stuck = true;
                self.velocity = [0.0; 3];
            } else {
                self.stuck = false;
            }
        }
        self.no_clip = server.no_clip;
    }

    /// One client tick of flight. `owner_eye` steers a returning loyalty
    /// trident (no-clip) towards its thrower at its current speed; the
    /// server's updates still decide where it really is.
    pub fn tick(
        &mut self,
        world: &impl CollisionWorld,
        owner_eye: Option<[f64; 3]>,
        scratch: &mut Vec<Aabb>,
    ) {
        self.prev = self.pos;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;
        self.shake = self.shake.saturating_sub(1);
        if self.correction_ticks > 0 {
            let share = 1.0 / f64::from(self.correction_ticks);
            for i in 0..3 {
                let step = self.correction[i] * share;
                self.pos[i] += step;
                self.correction[i] -= step;
            }
            self.correction_ticks -= 1;
        }
        if self.stuck || self.stopped {
            return;
        }
        if self.no_clip {
            if let Some(eye) = owner_eye {
                let to = [0, 1, 2].map(|i| eye[i] - self.pos[i]);
                let distance = length_sq(to).sqrt();
                let speed = length_sq(self.velocity).sqrt();
                if distance > 1e-6 && speed > 1e-6 {
                    self.velocity = to.map(|d| d / distance * speed.min(distance));
                }
            }
            self.advance();
            self.follow_motion();
            return;
        }
        match self.kind {
            ProjectileKind::Arrow | ProjectileKind::Trident => self.tick_arrow(world, scratch),
            ProjectileKind::Thrown | ProjectileKind::Potion | ProjectileKind::ExperienceBottle => {
                self.tick_thrown(world, scratch)
            }
        }
    }

    fn drag(&self, world: &impl CollisionWorld) -> f64 {
        f64::from(if in_water(world, self.pos) {
            self.kind.water_drag()
        } else {
            DRAG
        })
    }

    fn advance(&mut self) {
        for i in 0..3 {
            self.pos[i] += self.velocity[i];
        }
    }

    fn follow_motion(&mut self) {
        if length_sq(self.velocity) < 1e-12 {
            return;
        }
        let (yaw, pitch) = motion_angles(self.velocity);
        self.prev_yaw = unwrap_towards(self.prev_yaw, yaw);
        self.prev_pitch = unwrap_towards(self.prev_pitch, pitch);
        self.yaw = self.prev_yaw + (yaw - self.prev_yaw) * ROTATION_FOLLOW;
        self.pitch = self.prev_pitch + (pitch - self.prev_pitch) * ROTATION_FOLLOW;
    }

    fn trace(&self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) -> Option<[f64; 3]> {
        if length_sq(self.velocity) < 1e-12 {
            return None;
        }
        raycast_block_in(world, self.pos, self.velocity, 1.0, scratch).map(|hit| hit.hit)
    }

    fn tick_arrow(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        if let Some(hit) = self.trace(world, scratch) {
            let length = length_sq(self.velocity).sqrt();
            let back = self.velocity.map(|v| v / length * STICK_BACK_OFF);
            self.follow_motion();
            self.pos = [0, 1, 2].map(|i| hit[i] - back[i]);
            self.velocity = [0.0; 3];
            self.stuck = true;
            self.shake = SHAKE_TICKS;
            return;
        }
        self.advance();
        self.follow_motion();
        let drag = self.drag(world);
        self.velocity = self.velocity.map(|v| v * drag);
        self.velocity[1] -= self.kind.gravity();
    }

    fn tick_thrown(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        self.velocity[1] -= self.kind.gravity();
        let drag = self.drag(world);
        self.velocity = self.velocity.map(|v| v * drag);
        if let Some(hit) = self.trace(world, scratch) {
            self.pos = hit;
            self.stopped = true;
            return;
        }
        self.advance();
        self.follow_motion();
    }

    /// The pose `t` (0 to 1) of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> ProjectilePose {
        let t64 = f64::from(t);
        ProjectilePose {
            position: [0, 1, 2].map(|i| self.prev[i] + (self.pos[i] - self.prev[i]) * t64),
            yaw: self.prev_yaw + (self.yaw - self.prev_yaw) * t,
            pitch: self.prev_pitch + (self.pitch - self.prev_pitch) * t,
            shake: (self.shake as f32 - t).max(0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::{BlockPhysics, push_block_boxes};

    /// Air everywhere, a stone wall at `x == wall`, water below `water_top`.
    struct TestWorld {
        wall: Option<i32>,
        water_top: i32,
    }

    impl CollisionWorld for TestWorld {
        fn block_physics(&self, x: i32, y: i32, _z: i32) -> BlockPhysics {
            if Some(x) == self.wall {
                BlockPhysics::SOLID
            } else if y < self.water_top {
                BlockPhysics {
                    kind: BlockKind::Water,
                    ..BlockPhysics::AIR
                }
            } else {
                BlockPhysics::AIR
            }
        }

        fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
            push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
        }

        fn is_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    const OPEN: TestWorld = TestWorld {
        wall: None,
        water_top: -1000,
    };

    fn server(position: [f64; 3], velocity: [f64; 3]) -> ServerState {
        ServerState {
            position,
            velocity,
            in_ground: false,
            no_clip: false,
        }
    }

    #[test]
    fn kinds_come_from_entity_names() {
        assert_eq!(
            ProjectileKind::of_entity("minecraft:arrow"),
            Some(ProjectileKind::Arrow)
        );
        assert_eq!(
            ProjectileKind::of_entity("minecraft:spectral_arrow"),
            Some(ProjectileKind::Arrow)
        );
        assert_eq!(
            ProjectileKind::of_entity("trident"),
            Some(ProjectileKind::Trident)
        );
        for name in ["snowball", "egg", "ender_pearl"] {
            assert_eq!(
                ProjectileKind::of_entity(name),
                Some(ProjectileKind::Thrown)
            );
        }
        assert_eq!(ProjectileKind::of_entity("minecraft:zombie"), None);
    }

    #[test]
    fn an_arrow_moves_then_drags_then_falls() {
        let mut p = Projectile::new(
            ProjectileKind::Arrow,
            server([0.5, 100.0, 0.5], [0.0, 0.0, 3.0]),
            0.0,
            0.0,
        );
        let mut scratch = Vec::new();
        p.tick(&OPEN, None, &mut scratch);
        assert_eq!(p.position(), [0.5, 100.0, 3.5]);
        let v = p.velocity();
        assert!((v[2] - 3.0 * f64::from(DRAG)).abs() < 1e-12);
        assert!((v[1] + ARROW_GRAVITY).abs() < 1e-12);
    }

    #[test]
    fn an_arrow_falls_towards_the_wiki_terminal_velocity() {
        let mut p = Projectile::new(
            ProjectileKind::Arrow,
            server([0.5, 100_000.0, 0.5], [0.0; 3]),
            0.0,
            0.0,
        );
        let mut scratch = Vec::new();
        for _ in 0..3000 {
            p.tick(&OPEN, None, &mut scratch);
        }
        assert!((p.velocity()[1] + 5.0).abs() < 1e-3, "{:?}", p.velocity());
    }

    #[test]
    fn a_snowball_falls_towards_the_wiki_terminal_velocity() {
        let mut p = Projectile::new(
            ProjectileKind::Thrown,
            server([0.5, 10_000.0, 0.5], [0.0; 3]),
            0.0,
            0.0,
        );
        let mut scratch = Vec::new();
        for _ in 0..3000 {
            p.tick(&OPEN, None, &mut scratch);
        }
        // Gravity before drag: 0.03 * 0.99 / 0.01 = 2.97.
        assert!((p.velocity()[1] + 2.97).abs() < 1e-3, "{:?}", p.velocity());
    }

    #[test]
    fn potions_and_bottles_fall_towards_their_wiki_terminal_velocities() {
        for (kind, terminal) in [
            (ProjectileKind::Potion, 4.95),
            (ProjectileKind::ExperienceBottle, 6.93),
        ] {
            let mut p = Projectile::new(kind, server([0.5, 100_000.0, 0.5], [0.0; 3]), 0.0, 0.0);
            let mut scratch = Vec::new();
            for _ in 0..3000 {
                p.tick(&OPEN, None, &mut scratch);
            }
            assert!(
                (p.velocity()[1] + terminal).abs() < 1e-3,
                "{kind:?} {:?}",
                p.velocity()
            );
        }
    }

    #[test]
    fn non_finite_server_state_is_ignored() {
        let mut p = Projectile::new(
            ProjectileKind::Arrow,
            server([0.5, 100.0, 0.5], [0.0, 0.0, 1.0]),
            0.0,
            0.0,
        );
        p.sync(server([f64::NAN, 100.0, 0.5], [f64::INFINITY, 1.0, 1.0]));
        assert_eq!(p.position(), [0.5, 100.0, 0.5]);
        let mut scratch = Vec::new();
        p.tick(&OPEN, None, &mut scratch);
        assert!(p.position().iter().all(|v| v.is_finite()));
    }

    #[test]
    fn water_slows_arrows_and_snowballs_but_not_tridents() {
        let water = TestWorld {
            wall: None,
            water_top: 200,
        };
        let speed_after = |kind| {
            let mut p = Projectile::new(kind, server([0.5, 100.0, 0.5], [1.0, 0.0, 0.0]), 0.0, 0.0);
            let mut scratch = Vec::new();
            p.tick(&water, None, &mut scratch);
            p.velocity()[0]
        };
        assert!((speed_after(ProjectileKind::Arrow) - 0.6).abs() < 1e-6);
        assert!((speed_after(ProjectileKind::Trident) - 0.99).abs() < 1e-6);
        assert!((speed_after(ProjectileKind::Thrown) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn an_arrow_sticks_a_twentieth_back_from_the_wall_and_quivers() {
        let wall = TestWorld {
            wall: Some(5),
            water_top: -1000,
        };
        let mut p = Projectile::new(
            ProjectileKind::Arrow,
            server([4.0, 100.5, 0.5], [2.0, 0.0, 0.0]),
            0.0,
            0.0,
        );
        let mut scratch = Vec::new();
        p.tick(&wall, None, &mut scratch);
        assert!(p.is_stuck());
        assert!((p.position()[0] - (5.0 - STICK_BACK_OFF)).abs() < 1e-9);
        assert_eq!(p.velocity(), [0.0; 3]);
        assert_eq!(p.sample(0.0).shake, SHAKE_TICKS as f32);
        let at = p.position();
        for _ in 0..20 {
            p.tick(&wall, None, &mut scratch);
        }
        assert_eq!(p.position(), at, "a stuck arrow stays put");
        assert_eq!(p.sample(0.0).shake, 0.0);
        assert!(
            (p.sample(0.0).yaw - 90.0).abs() < 1e-3,
            "it points along +X"
        );
    }

    #[test]
    fn a_snowball_stops_at_the_wall_and_waits_for_the_server() {
        let wall = TestWorld {
            wall: Some(5),
            water_top: -1000,
        };
        let mut p = Projectile::new(
            ProjectileKind::Thrown,
            server([4.0, 100.5, 0.5], [2.0, 0.0, 0.0]),
            0.0,
            0.0,
        );
        let mut scratch = Vec::new();
        p.tick(&wall, None, &mut scratch);
        assert!((p.position()[0] - 5.0).abs() < 1e-9);
        p.tick(&wall, None, &mut scratch);
        assert!((p.position()[0] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_server_position_is_blended_in_over_three_ticks() {
        let start = server([0.0, 100.0, 0.0], [0.0; 3]);
        let mut p = Projectile::new(ProjectileKind::Arrow, start, 0.0, 0.0);
        let mut scratch = Vec::new();
        p.sync(ServerState {
            in_ground: true,
            ..start
        });
        p.sync(ServerState {
            position: [0.3, 100.0, 0.0],
            in_ground: true,
            ..start
        });
        let mut xs = Vec::new();
        for _ in 0..4 {
            p.tick(&OPEN, None, &mut scratch);
            xs.push(p.position()[0]);
        }
        assert!((xs[0] - 0.1).abs() < 1e-9, "{xs:?}");
        assert!((xs[1] - 0.2).abs() < 1e-9, "{xs:?}");
        assert!((xs[2] - 0.3).abs() < 1e-9, "{xs:?}");
        assert!((xs[3] - 0.3).abs() < 1e-9, "{xs:?}");
    }

    #[test]
    fn a_far_server_position_is_taken_at_once() {
        let start = server([0.0, 100.0, 0.0], [0.0; 3]);
        let mut p = Projectile::new(ProjectileKind::Thrown, start, 0.0, 0.0);
        p.sync(server([10.0, 100.0, 0.0], [0.0; 3]));
        assert_eq!(p.position(), [10.0, 100.0, 0.0]);
    }

    #[test]
    fn in_ground_from_the_server_stops_and_shakes_and_its_end_frees_the_arrow() {
        let start = server([0.0, 100.0, 0.0], [1.0, 0.0, 0.0]);
        let mut p = Projectile::new(ProjectileKind::Arrow, start, 0.0, 0.0);
        p.sync(ServerState {
            in_ground: true,
            ..start
        });
        assert!(p.is_stuck());
        assert_eq!(p.velocity(), [0.0; 3]);
        assert_eq!(p.sample(0.0).shake, SHAKE_TICKS as f32);
        p.sync(start);
        assert!(!p.is_stuck());
        let mut scratch = Vec::new();
        let y = p.position()[1];
        p.tick(&OPEN, None, &mut scratch);
        p.tick(&OPEN, None, &mut scratch);
        assert!(p.position()[1] < y, "a freed arrow falls");
    }

    #[test]
    fn a_returning_trident_flies_through_walls_towards_its_owner() {
        let wall = TestWorld {
            wall: Some(5),
            water_top: -1000,
        };
        let state = ServerState {
            position: [8.0, 100.0, 0.0],
            velocity: [-0.5, 0.0, 0.0],
            in_ground: false,
            no_clip: true,
        };
        let mut p = Projectile::new(ProjectileKind::Trident, state, 0.0, 0.0);
        let mut scratch = Vec::new();
        let owner = Some([0.0, 101.0, 0.0]);
        for _ in 0..20 {
            p.tick(&wall, owner, &mut scratch);
        }
        assert!(!p.is_stuck());
        let [x, y, _] = p.position();
        assert!(x < 1.0, "it passed the wall at x 5: {x}");
        assert!(y > 100.0, "no gravity while returning: {y}");
    }

    #[test]
    fn yaw_and_pitch_follow_the_flight_direction() {
        assert_eq!(motion_angles([0.0, 0.0, 1.0]), (0.0, 0.0));
        let (yaw, pitch) = motion_angles([1.0, 0.0, 0.0]);
        assert!((yaw - 90.0).abs() < 1e-4 && pitch.abs() < 1e-4);
        let (_, pitch) = motion_angles([0.0, 1.0, 1.0]);
        assert!((pitch - 45.0).abs() < 1e-4);
        assert_eq!(unwrap_towards(170.0, -170.0), -190.0);
    }
}
