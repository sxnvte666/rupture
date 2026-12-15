//! Dropped items (`minecraft:item` entities): the item's flat sprite or small
//! block, bobbing and spinning slowly. Each distinct item is baked once with
//! the held-item baker and kept in one cell of a small ring of texture cells.

use glam::{Mat3, Mat4, Vec3};
use mako_assets::{HELD_ATLAS, HeldSprite, Image};
use mako_physics_v774::ProjectileKind;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::v774::hand::{display_matrix, held_quads};
use mako_render::v774::{EntityMeshV774, MobQuad};
use mako_world_v774::{Entity, World};
use rustc_hash::FxHashMap;

use super::held_item_slot;
use super::projectiles::thrown_item;

pub const ITEM_ENTITY: &str = "minecraft:item";
/// The entity metadata index of an item entity's stack.
pub const ITEM_DATA_INDEX: u8 = 8;
/// Cells for dropped items and items held by other players and mobs.
pub const ITEM_RING_SLOTS: usize = 14;
/// Equipment slots of Set Equipment: the main hand and the off hand.
pub const MAIN_HAND: u8 = 0;
pub const OFF_HAND: u8 = 1;

const MAX_BAKED: usize = 512;
const FLAT_SCALE: f32 = 0.5;
const BLOCK_SCALE: f32 = 0.25;
const BOB_AMPLITUDE: f32 = 0.1;
const BOB_TICKS: f32 = 10.0;
const SPIN_TICKS: f32 = 20.0;
const COPY_SPREAD: f32 = 0.15;

/// The first texture cell of the item ring: right after the held item.
pub fn item_ring_start() -> u16 {
    held_item_slot() + 1
}

/// How high the item floats above the ground: a slow sine between 0 and 0.2.
pub fn bob(age: f32, phase: f32) -> f32 {
    (age / BOB_TICKS + phase).sin() * BOB_AMPLITUDE + BOB_AMPLITUDE
}

/// The spin angle in radians: one turn every 40 pi ticks, about 6 seconds.
pub fn spin(age: f32, phase: f32) -> f32 {
    age / SPIN_TICKS + phase
}

/// A start angle per entity so a pile does not move in step.
pub fn phase_of(uuid: u128) -> f32 {
    let mut x = (uuid as u64) ^ ((uuid >> 64) as u64);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x & 0xFFFF) as f32 / 65536.0 * std::f32::consts::TAU
}

/// Bigger stacks are drawn as several copies: 1, 2, 3, 4 or 5.
pub fn copies(count: i32) -> usize {
    match count {
        ..=1 => 1,
        2..=16 => 2,
        17..=32 => 3,
        33..=48 => 4,
        _ => 5,
    }
}

fn copy_offset(phase: f32, index: usize) -> Vec3 {
    if index == 0 {
        return Vec3::ZERO;
    }
    let angle = phase + index as f32 * 2.4;
    Vec3::new(angle.cos(), 0.0, angle.sin()) * COPY_SPREAD
}

/// Places a model of the unit cube: scaled to its ground size, turned about
/// the vertical axis, resting on `position` plus the bobbing height.
pub fn model_matrix(position: Vec3, age: f32, phase: f32, block: bool) -> Mat4 {
    let scale = if block { BLOCK_SCALE } else { FLAT_SCALE };
    let lift = Vec3::Y * (bob(age, phase) + scale * 0.5);
    Mat4::from_translation(position + lift)
        * Mat4::from_rotation_y(spin(age, phase))
        * Mat4::from_scale(Vec3::splat(scale))
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// The stack an item entity carries, once its metadata arrived.
pub fn stack_of(entity: &Entity) -> Option<&Slot> {
    match entity.metadata.get(&ITEM_DATA_INDEX)? {
        EntityDataValue::ItemStack(slot) if !slot.is_empty() => Some(slot),
        _ => None,
    }
}

/// What a frame needs to know about one dropped item besides its name.
#[derive(Debug, Clone, Copy)]
pub struct ItemLook {
    pub count: i32,
    pub uuid: u128,
    /// Camera-relative feet position.
    pub position: Vec3,
    pub age: f32,
    pub brightness: f32,
}

#[derive(Default)]
pub struct DroppedItems {
    baked: FxHashMap<String, Option<HeldSprite>>,
    resident: FxHashMap<String, u16>,
    ring: [Option<(String, u64)>; ITEM_RING_SLOTS],
    frame: u64,
    uploads: Vec<(u16, Image)>,
    quads: Vec<MobQuad>,
}

impl DroppedItems {
    /// Makes sure every item lying within `range` of `center` has a texture
    /// cell. `bake` loads an item the first time it is seen.
    pub fn prepare(
        &mut self,
        world: &World,
        center: [f64; 3],
        range: f64,
        bake: &mut dyn FnMut(&str) -> Option<HeldSprite>,
    ) {
        self.frame += 1;
        for entity in world.entities.iter() {
            let distance: f64 = entity
                .position
                .iter()
                .zip(center)
                .map(|(a, b)| (a - b) * (a - b))
                .sum();
            if distance > range * range {
                continue;
            }
            // Held items first: a full ring skips what comes last.
            for hand in [MAIN_HAND, OFF_HAND] {
                if let Some(name) = entity
                    .equipment
                    .get(&hand)
                    .filter(|stack| !stack.is_empty())
                    .and_then(|stack| world.item_name(stack.item_id))
                {
                    self.ensure(name, bake);
                }
            }
            let Some(kind) = world.entity_name(entity.id) else {
                continue;
            };
            let item = if kind == ITEM_ENTITY {
                stack_of(entity).and_then(|stack| world.item_name(stack.item_id))
            } else if ProjectileKind::of_entity(kind).is_some_and(ProjectileKind::is_item) {
                thrown_item(world, entity, kind)
            } else {
                None
            };
            if let Some(name) = item {
                self.ensure(name, bake);
            }
        }
    }

    fn ensure(&mut self, name: &str, bake: &mut dyn FnMut(&str) -> Option<HeldSprite>) {
        if let Some(&slot) = self.resident.get(name) {
            let index = usize::from(slot - item_ring_start());
            if let Some((_, used)) = &mut self.ring[index] {
                *used = self.frame;
            }
            return;
        }
        if !self.baked.contains_key(name) {
            if self.baked.len() >= MAX_BAKED {
                let resident = &self.resident;
                self.baked.retain(|key, _| resident.contains_key(key));
            }
            self.baked.insert(name.to_string(), bake(name));
        }
        let Some(Some(sprite)) = self.baked.get(name) else {
            return;
        };
        let frame = self.frame;
        let free =
            |entry: &Option<(String, u64)>| entry.as_ref().is_none_or(|(_, used)| *used < frame);
        let Some(index) = (0..ITEM_RING_SLOTS)
            .filter(|&i| free(&self.ring[i]))
            .min_by_key(|&i| self.ring[i].as_ref().map_or(0, |(_, used)| *used))
        else {
            return;
        };
        if let Some((old, _)) = self.ring[index].take() {
            self.resident.remove(&old);
        }
        let slot = item_ring_start() + index as u16;
        self.ring[index] = Some((name.to_string(), frame));
        self.resident.insert(name.to_string(), slot);
        self.uploads.push((slot, sprite.atlas.clone()));
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.uploads.drain(..)
    }

    /// Draws an item held in a hand whose arm part has the model matrix
    /// `arm` (vanilla `ItemInHandLayer`: turn the item out of the fist, then
    /// the item's third-person display transform, mirrored for the left hand).
    pub fn draw_held(
        &mut self,
        name: &str,
        arm: Mat4,
        left: bool,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let (Some(&slot), Some(Some(sprite))) = (self.resident.get(name), self.baked.get(name))
        else {
            return;
        };
        let side = if left { -1.0 } else { 1.0 };
        let mut display = sprite.model.third_person;
        if left {
            display.translation[0] = -display.translation[0];
            display.rotation[1] = -display.rotation[1];
            display.rotation[2] = -display.rotation[2];
        }
        let matrix = arm
            * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
            * Mat4::from_rotation_y(std::f32::consts::PI)
            * Mat4::from_translation(Vec3::new(side / 16.0, 0.125, -0.625))
            * display_matrix(&display);
        self.quads.clear();
        held_quads(
            matrix,
            &sprite.model,
            HELD_ATLAS as f32,
            Mat3::IDENTITY,
            &mut self.quads,
        );
        mesh.push(&self.quads, false, slot, [HELD_ATLAS; 2], brightness, false);
    }

    /// Draws an item's model with `matrix` (a thrown snowball, egg or ender
    /// pearl facing the camera). Items without a texture cell are skipped.
    pub fn draw_sprite(
        &mut self,
        name: &str,
        matrix: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let (Some(&slot), Some(Some(sprite))) = (self.resident.get(name), self.baked.get(name))
        else {
            return;
        };
        self.quads.clear();
        held_quads(
            matrix,
            &sprite.model,
            HELD_ATLAS as f32,
            Mat3::IDENTITY,
            &mut self.quads,
        );
        mesh.push(&self.quads, false, slot, [HELD_ATLAS; 2], brightness, false);
    }

    /// Draws one item entity at `position` (camera-relative feet). Items
    /// without a texture cell are skipped.
    pub fn draw(&mut self, name: &str, look: &ItemLook, mesh: &mut EntityMeshV774) {
        let ItemLook {
            count,
            uuid,
            position,
            age,
            brightness,
        } = *look;
        let (Some(&slot), Some(Some(sprite))) = (self.resident.get(name), self.baked.get(name))
        else {
            return;
        };
        let phase = phase_of(uuid);
        self.quads.clear();
        for index in 0..copies(count) {
            let matrix = model_matrix(
                position + copy_offset(phase, index),
                age,
                phase,
                sprite.model.block,
            );
            held_quads(
                matrix,
                &sprite.model,
                HELD_ATLAS as f32,
                Mat3::IDENTITY,
                &mut self.quads,
            );
        }
        mesh.push(&self.quads, false, slot, [HELD_ATLAS; 2], brightness, false);
    }
}

#[cfg(test)]
mod tests {
    use mako_assets::{HeldModel, HeldQuad, ItemDisplay};

    use super::*;

    fn sprite(block: bool) -> HeldSprite {
        HeldSprite {
            model: HeldModel {
                quads: vec![HeldQuad {
                    corners: [
                        [0.0, 1.0, 0.5],
                        [1.0, 1.0, 0.5],
                        [1.0, 0.0, 0.5],
                        [0.0, 0.0, 0.5],
                    ],
                    uv: [[1.0, 1.0], [17.0, 1.0], [17.0, 17.0], [1.0, 17.0]],
                    normal: [0.0, 0.0, 1.0],
                    tint: 255,
                }],
                block,
                frame_turned: false,
                third_person: ItemDisplay::default(),
                first_person: ItemDisplay::default(),
            },
            atlas: Image {
                width: HELD_ATLAS,
                height: HELD_ATLAS,
                rgba: vec![255; (HELD_ATLAS * HELD_ATLAS * 4) as usize],
            },
        }
    }

    fn held_centre(left: bool, holding: [bool; 2]) -> Vec3 {
        use mako_render::v774::{MAX_PARTS, MobPose, mob_model};
        let player = mob_model("minecraft:player").unwrap();
        let pose = MobPose {
            holding,
            ..MobPose::default()
        };
        let mut quads = Vec::new();
        let mut mats = [Mat4::IDENTITY; MAX_PARTS];
        player.quads_and_parts(&pose, &mut quads, &mut mats);
        let arm = player
            .part_index(if left { "left_arm" } else { "right_arm" })
            .unwrap();
        let mut items = DroppedItems::default();
        items.ensure("minecraft:stick", &mut |_| Some(sprite(false)));
        let mut mesh = EntityMeshV774::default();
        items.draw_held("minecraft:stick", mats[arm], left, 1.0, &mut mesh);
        assert!(!items.quads.is_empty());
        let corners: Vec<Vec3> = items.quads.iter().flat_map(|q| q.corners).collect();
        corners.iter().sum::<Vec3>() / corners.len() as f32
    }

    #[test]
    fn a_held_item_sits_in_the_hand_in_front_of_the_body() {
        // Body yaw 0 faces +Z; the right hand is on -X, the left on +X.
        let right = held_centre(false, [true, false]);
        assert!(right.x < -0.15 && right.x > -0.7, "{right}");
        assert!(right.y > 0.3 && right.y < 1.1, "{right}");
        assert!(right.z > 0.0, "the item points forward: {right}");
        let left = held_centre(true, [false, true]);
        assert!(left.x > 0.15 && left.x < 0.7, "{left}");
        assert!((left.y - right.y).abs() < 1e-3);
    }

    #[test]
    fn bobbing_stays_between_zero_and_two_tenths_and_repeats() {
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        for tick in 0..200 {
            let height = bob(tick as f32, 1.3);
            low = low.min(height);
            high = high.max(height);
        }
        assert!((-1e-6..0.01).contains(&low), "{low}");
        assert!(high <= 0.2 + 1e-6 && high > 0.19, "{high}");
        let period = std::f32::consts::TAU * BOB_TICKS;
        assert!((bob(7.0, 0.4) - bob(7.0 + period, 0.4)).abs() < 1e-4);
        assert!((bob(0.0, 0.0) - 0.1).abs() < 1e-6, "starts at mid height");
    }

    #[test]
    fn spinning_is_slow_and_starts_at_the_phase() {
        assert_eq!(spin(0.0, 0.7), 0.7);
        let quarter_turn_ticks = std::f32::consts::FRAC_PI_2 * SPIN_TICKS;
        assert!((spin(quarter_turn_ticks, 0.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!(spin(20.0, 0.0) < 1.1, "about one radian a second");
    }

    #[test]
    fn phases_differ_between_entities_and_stay_in_one_turn() {
        let phases: Vec<f32> = (0..16).map(|id| phase_of(0x6d61_0000 | id)).collect();
        assert!(
            phases
                .iter()
                .all(|p| (0.0..std::f32::consts::TAU).contains(p))
        );
        let mut distinct = phases.clone();
        distinct.sort_by(f32::total_cmp);
        distinct.dedup();
        assert!(distinct.len() > 12);
    }

    #[test]
    fn stacks_show_more_copies_as_they_grow() {
        let counts = [1, 2, 16, 17, 32, 33, 48, 49, 64];
        let shown: Vec<usize> = counts.iter().map(|&c| copies(c)).collect();
        assert_eq!(shown, [1, 2, 2, 3, 3, 4, 4, 5, 5]);
        assert_eq!(copies(0), 1);
    }

    #[test]
    fn a_flat_item_rests_on_the_ground_and_a_block_is_smaller() {
        let origin = Vec3::new(10.0, 64.0, -3.0);
        let flat = model_matrix(origin, 0.0, 0.0, false);
        let low = flat.transform_point3(Vec3::new(0.5, 0.0, 0.5));
        let high = flat.transform_point3(Vec3::new(0.5, 1.0, 0.5));
        assert!((high.y - low.y - 0.5).abs() < 1e-5, "half a block tall");
        assert!(
            (low.y - (64.0 + 0.1)).abs() < 1e-5,
            "bottom at ground + bob"
        );
        assert!((low.x - 10.0).abs() < 1e-5 && (low.z + 3.0).abs() < 1e-5);
        let block = model_matrix(origin, 0.0, 0.0, true);
        let size = block.transform_point3(Vec3::ONE) - block.transform_point3(Vec3::ZERO);
        assert!((size.x.abs() - 0.25).abs() < 1e-5 || (size.z.abs() - 0.25).abs() < 1e-5);
        assert!((size.y - 0.25).abs() < 1e-5);
    }

    #[test]
    fn the_model_turns_about_its_own_centre() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let before = model_matrix(origin, 0.0, 0.0, false);
        let after = model_matrix(origin, 40.0, 0.0, false);
        let centre = |m: Mat4| m.transform_point3(Vec3::splat(0.5));
        let (a, b) = (centre(before), centre(after));
        assert!((a.x - b.x).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5);
        let corner = |m: Mat4| m.transform_point3(Vec3::new(1.0, 0.5, 0.5));
        assert!((corner(before) - corner(after)).length() > 0.05, "it spins");
    }

    #[test]
    fn the_ring_keeps_items_resident_and_never_evicts_one_used_this_frame() {
        let mut items = DroppedItems::default();
        let mut bake = |_: &str| Some(sprite(false));
        items.frame = 1;
        for n in 0..ITEM_RING_SLOTS {
            items.ensure(&format!("minecraft:item_{n}"), &mut bake);
        }
        assert_eq!(items.resident.len(), ITEM_RING_SLOTS);
        items.ensure("minecraft:extra", &mut bake);
        assert!(
            !items.resident.contains_key("minecraft:extra"),
            "every cell was used this frame"
        );
        assert_eq!(items.drain_uploads().count(), ITEM_RING_SLOTS);
        items.frame = 2;
        items.ensure("minecraft:item_3", &mut bake);
        items.ensure("minecraft:extra", &mut bake);
        assert!(items.resident.contains_key("minecraft:extra"));
        assert!(items.resident.contains_key("minecraft:item_3"));
        assert_eq!(items.resident.len(), ITEM_RING_SLOTS);
        assert_eq!(items.drain_uploads().count(), 1);
        let slots: std::collections::HashSet<u16> = items.resident.values().copied().collect();
        assert_eq!(slots.len(), ITEM_RING_SLOTS, "one cell per item");
        assert!(slots.iter().all(|s| *s >= item_ring_start()));
    }

    #[test]
    fn drawing_needs_a_resident_item_and_repeats_the_model_per_copy() {
        let mut items = DroppedItems::default();
        let mut mesh = EntityMeshV774::default();
        let at = Vec3::new(0.0, 0.0, 5.0);
        let look = |count| ItemLook {
            count,
            uuid: 1,
            position: at,
            age: 0.0,
            brightness: 1.0,
        };
        items.draw("minecraft:stone", &look(1), &mut mesh);
        assert!(mesh.is_empty(), "not baked yet");
        items.frame = 1;
        items.ensure("minecraft:stone", &mut |_| Some(sprite(true)));
        items.draw("minecraft:stone", &look(1), &mut mesh);
        assert_eq!(mesh.quad_count(), 1);
        items.draw("minecraft:stone", &look(40), &mut mesh);
        assert_eq!(mesh.quad_count(), 1 + 4);
    }
}
