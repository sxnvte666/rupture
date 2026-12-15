pub mod clientbound;
pub mod misc;
pub mod particle;
pub mod players;
pub mod server_ui;
pub mod serverbound;
pub mod sound;
pub mod tiles;
pub mod window;

use crate::error::Result;
use crate::packet::Packet;

#[derive(Debug, Clone, PartialEq)]
pub enum ClientboundPacket {
    KeepAlive(clientbound::KeepAlive),
    JoinGame(clientbound::JoinGame),
    Chat(clientbound::ChatMessage),
    TimeUpdate(clientbound::TimeUpdate),
    SpawnPosition(clientbound::SpawnPosition),
    UpdateHealth(clientbound::UpdateHealth),
    Respawn(clientbound::Respawn),
    PlayerPositionAndLook(clientbound::PlayerPositionAndLook),
    HeldItemChange(clientbound::HeldItemChange),
    SetSlot(clientbound::SetSlot),
    WindowItems(clientbound::WindowItems),
    EntityEffect(clientbound::EntityEffect),
    RemoveEntityEffect(clientbound::RemoveEntityEffect),
    ConfirmTransaction(clientbound::ConfirmTransaction),
    ChunkData(clientbound::ChunkData),
    MultiBlockChange(clientbound::MultiBlockChange),
    BlockChange(clientbound::BlockChange),
    BlockBreakAnimation(clientbound::BlockBreakAnimation),
    MapChunkBulk(clientbound::MapChunkBulk),
    ChangeGameState(clientbound::ChangeGameState),
    AttachEntity(clientbound::AttachEntity),
    EntityProperties(clientbound::EntityProperties),
    SpawnGlobalEntity(clientbound::SpawnGlobalEntity),
    PluginMessage(clientbound::PluginMessage),
    Disconnect(clientbound::Disconnect),
    SetCompression(clientbound::SetCompression),
    SpawnPlayer(clientbound::SpawnPlayer),
    SpawnObject(clientbound::SpawnObject),
    SpawnMob(clientbound::SpawnMob),
    SpawnPainting(clientbound::SpawnPainting),
    SpawnExperienceOrb(clientbound::SpawnExperienceOrb),
    EntityVelocity(clientbound::EntityVelocity),
    EntityEquipment(clientbound::EntityEquipment),
    DestroyEntities(clientbound::DestroyEntities),
    EntityRelativeMove(clientbound::EntityRelativeMove),
    EntityLook(clientbound::EntityLook),
    EntityLookAndRelativeMove(clientbound::EntityLookAndRelativeMove),
    EntityTeleport(clientbound::EntityTeleport),
    EntityHeadLook(clientbound::EntityHeadLook),
    Explosion(clientbound::Explosion),
    Particle(particle::Particle),
    SetExperience(clientbound::SetExperience),
    PlayerListItem(players::PlayerListItem),
    PlayerAbilities(clientbound::PlayerAbilities),
    Animation(players::Animation),
    EntityStatus(players::EntityStatus),
    EntityMetadata(players::EntityMetadata),
    OpenWindow(window::OpenWindow),
    CloseWindow(window::CloseWindow),
    WindowProperty(window::WindowProperty),
    SoundEffect(sound::SoundEffect),
    WorldEffect(sound::WorldEffect),
    UpdateBlockEntity(tiles::UpdateBlockEntity),
    UpdateSign(tiles::UpdateSign),
    BlockAction(tiles::BlockAction),
    ScoreboardObjective(server_ui::ScoreboardObjective),
    UpdateScore(server_ui::UpdateScore),
    DisplayScoreboard(server_ui::DisplayScoreboard),
    Teams(server_ui::Teams),
    PlayerListHeaderFooter(server_ui::PlayerListHeaderFooter),
    Title(server_ui::Title),
    ResourcePackSend(clientbound::ResourcePackSend),
    UseBed(misc::UseBed),
    CollectItem(misc::CollectItem),
    EntityIdle(misc::EntityIdle),
    Map(misc::Map),
    SignEditorOpen(misc::SignEditorOpen),
    Statistics(clientbound::Statistics),
    TabComplete(clientbound::TabComplete),
    ServerDifficulty(misc::ServerDifficulty),
    CombatEvent(misc::CombatEvent),
    Camera(misc::Camera),
    WorldBorder(misc::WorldBorder),
    UpdateEntityNbt(misc::UpdateEntityNbt),
    Unknown(i32),
}

impl ClientboundPacket {
    pub fn decode(payload: &[u8]) -> Result<Self> {
        use clientbound as c;
        let id = crate::packet::packet_id(payload)?;
        Ok(match id {
            c::KeepAlive::ID => Self::KeepAlive(c::KeepAlive::decode(payload)?),
            c::JoinGame::ID => Self::JoinGame(c::JoinGame::decode(payload)?),
            c::ChatMessage::ID => Self::Chat(c::ChatMessage::decode(payload)?),
            c::TimeUpdate::ID => Self::TimeUpdate(c::TimeUpdate::decode(payload)?),
            c::SpawnPosition::ID => Self::SpawnPosition(c::SpawnPosition::decode(payload)?),
            c::UpdateHealth::ID => Self::UpdateHealth(c::UpdateHealth::decode(payload)?),
            c::Respawn::ID => Self::Respawn(c::Respawn::decode(payload)?),
            c::PlayerPositionAndLook::ID => {
                Self::PlayerPositionAndLook(c::PlayerPositionAndLook::decode(payload)?)
            }
            c::HeldItemChange::ID => Self::HeldItemChange(c::HeldItemChange::decode(payload)?),
            c::SetSlot::ID => Self::SetSlot(c::SetSlot::decode(payload)?),
            c::WindowItems::ID => Self::WindowItems(c::WindowItems::decode(payload)?),
            c::EntityEffect::ID => Self::EntityEffect(c::EntityEffect::decode(payload)?),
            c::RemoveEntityEffect::ID => {
                Self::RemoveEntityEffect(c::RemoveEntityEffect::decode(payload)?)
            }
            c::ConfirmTransaction::ID => {
                Self::ConfirmTransaction(c::ConfirmTransaction::decode(payload)?)
            }
            c::ChunkData::ID => Self::ChunkData(c::ChunkData::decode(payload)?),
            c::MultiBlockChange::ID => {
                Self::MultiBlockChange(c::MultiBlockChange::decode(payload)?)
            }
            c::BlockChange::ID => Self::BlockChange(c::BlockChange::decode(payload)?),
            c::BlockBreakAnimation::ID => {
                Self::BlockBreakAnimation(c::BlockBreakAnimation::decode(payload)?)
            }
            c::MapChunkBulk::ID => Self::MapChunkBulk(c::MapChunkBulk::decode(payload)?),
            c::ChangeGameState::ID => Self::ChangeGameState(c::ChangeGameState::decode(payload)?),
            c::AttachEntity::ID => Self::AttachEntity(c::AttachEntity::decode(payload)?),
            c::EntityProperties::ID => {
                Self::EntityProperties(c::EntityProperties::decode(payload)?)
            }
            c::SpawnGlobalEntity::ID => {
                Self::SpawnGlobalEntity(c::SpawnGlobalEntity::decode(payload)?)
            }
            c::PluginMessage::ID => Self::PluginMessage(c::PluginMessage::decode(payload)?),
            c::Disconnect::ID => Self::Disconnect(c::Disconnect::decode(payload)?),
            c::SetCompression::ID => Self::SetCompression(c::SetCompression::decode(payload)?),
            c::SpawnPlayer::ID => Self::SpawnPlayer(c::SpawnPlayer::decode(payload)?),
            c::SpawnObject::ID => Self::SpawnObject(c::SpawnObject::decode(payload)?),
            c::SpawnMob::ID => Self::SpawnMob(c::SpawnMob::decode(payload)?),
            c::SpawnPainting::ID => Self::SpawnPainting(c::SpawnPainting::decode(payload)?),
            c::SpawnExperienceOrb::ID => {
                Self::SpawnExperienceOrb(c::SpawnExperienceOrb::decode(payload)?)
            }
            c::EntityVelocity::ID => Self::EntityVelocity(c::EntityVelocity::decode(payload)?),
            c::EntityEquipment::ID => Self::EntityEquipment(c::EntityEquipment::decode(payload)?),
            c::DestroyEntities::ID => Self::DestroyEntities(c::DestroyEntities::decode(payload)?),
            c::EntityRelativeMove::ID => {
                Self::EntityRelativeMove(c::EntityRelativeMove::decode(payload)?)
            }
            c::EntityLook::ID => Self::EntityLook(c::EntityLook::decode(payload)?),
            c::EntityLookAndRelativeMove::ID => {
                Self::EntityLookAndRelativeMove(c::EntityLookAndRelativeMove::decode(payload)?)
            }
            c::EntityTeleport::ID => Self::EntityTeleport(c::EntityTeleport::decode(payload)?),
            c::EntityHeadLook::ID => Self::EntityHeadLook(c::EntityHeadLook::decode(payload)?),
            c::Explosion::ID => Self::Explosion(c::Explosion::decode(payload)?),
            particle::Particle::ID => Self::Particle(particle::Particle::decode(payload)?),
            c::SetExperience::ID => Self::SetExperience(c::SetExperience::decode(payload)?),
            players::PlayerListItem::ID => {
                Self::PlayerListItem(players::PlayerListItem::decode(payload)?)
            }
            c::PlayerAbilities::ID => Self::PlayerAbilities(c::PlayerAbilities::decode(payload)?),
            players::Animation::ID => Self::Animation(players::Animation::decode(payload)?),
            players::EntityStatus::ID => {
                Self::EntityStatus(players::EntityStatus::decode(payload)?)
            }
            players::EntityMetadata::ID => {
                Self::EntityMetadata(players::EntityMetadata::decode(payload)?)
            }
            window::OpenWindow::ID => Self::OpenWindow(window::OpenWindow::decode(payload)?),
            window::CloseWindow::ID => Self::CloseWindow(window::CloseWindow::decode(payload)?),
            window::WindowProperty::ID => {
                Self::WindowProperty(window::WindowProperty::decode(payload)?)
            }
            sound::SoundEffect::ID => Self::SoundEffect(sound::SoundEffect::decode(payload)?),
            sound::WorldEffect::ID => Self::WorldEffect(sound::WorldEffect::decode(payload)?),
            tiles::UpdateBlockEntity::ID => {
                Self::UpdateBlockEntity(tiles::UpdateBlockEntity::decode(payload)?)
            }
            tiles::UpdateSign::ID => Self::UpdateSign(tiles::UpdateSign::decode(payload)?),
            tiles::BlockAction::ID => Self::BlockAction(tiles::BlockAction::decode(payload)?),
            server_ui::ScoreboardObjective::ID => {
                Self::ScoreboardObjective(server_ui::ScoreboardObjective::decode(payload)?)
            }
            server_ui::UpdateScore::ID => {
                Self::UpdateScore(server_ui::UpdateScore::decode(payload)?)
            }
            server_ui::DisplayScoreboard::ID => {
                Self::DisplayScoreboard(server_ui::DisplayScoreboard::decode(payload)?)
            }
            server_ui::Teams::ID => Self::Teams(server_ui::Teams::decode(payload)?),
            server_ui::PlayerListHeaderFooter::ID => {
                Self::PlayerListHeaderFooter(server_ui::PlayerListHeaderFooter::decode(payload)?)
            }
            server_ui::Title::ID => Self::Title(server_ui::Title::decode(payload)?),
            c::ResourcePackSend::ID => {
                Self::ResourcePackSend(c::ResourcePackSend::decode(payload)?)
            }
            misc::UseBed::ID => Self::UseBed(misc::UseBed::decode(payload)?),
            misc::CollectItem::ID => Self::CollectItem(misc::CollectItem::decode(payload)?),
            misc::EntityIdle::ID => Self::EntityIdle(misc::EntityIdle::decode(payload)?),
            misc::Map::ID => Self::Map(misc::Map::decode(payload)?),
            misc::SignEditorOpen::ID => {
                Self::SignEditorOpen(misc::SignEditorOpen::decode(payload)?)
            }
            c::Statistics::ID => Self::Statistics(c::Statistics::decode(payload)?),
            c::TabComplete::ID => Self::TabComplete(c::TabComplete::decode(payload)?),
            misc::ServerDifficulty::ID => {
                Self::ServerDifficulty(misc::ServerDifficulty::decode(payload)?)
            }
            misc::CombatEvent::ID => Self::CombatEvent(misc::CombatEvent::decode(payload)?),
            misc::Camera::ID => Self::Camera(misc::Camera::decode(payload)?),
            misc::WorldBorder::ID => Self::WorldBorder(misc::WorldBorder::decode(payload)?),
            misc::UpdateEntityNbt::ID => {
                Self::UpdateEntityNbt(misc::UpdateEntityNbt::decode(payload)?)
            }
            other => Self::Unknown(other),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClientPacket {
    KeepAlive(serverbound::KeepAlive),
    Chat(serverbound::Chat),
    UseEntity(serverbound::UseEntity),
    Player(serverbound::Player),
    Position(serverbound::PlayerPosition),
    Look(serverbound::PlayerLook),
    PositionAndLook(serverbound::PlayerPositionAndLook),
    PlayerDigging(serverbound::PlayerDigging),
    BlockPlacement(serverbound::PlayerBlockPlacement),
    HeldItemChange(serverbound::HeldItemChange),
    Animation(serverbound::Animation),
    EntityAction(serverbound::EntityAction),
    ConfirmTransaction(serverbound::ConfirmTransaction),
    PlayerAbilities(serverbound::PlayerAbilities),
    TabComplete(serverbound::TabComplete),
    ClientSettings(serverbound::ClientSettings),
    ClientStatus(serverbound::ClientStatus),
    PluginMessage(serverbound::PluginMessage),
    ClickWindow(window::ClickWindow),
    CloseWindow(window::CloseWindowRequest),
    ResourcePackStatus(serverbound::ResourcePackStatus),
    SteerVehicle(serverbound::SteerVehicle),
    CreativeInventory(serverbound::CreativeInventoryAction),
    EnchantItem(serverbound::EnchantItem),
    CreativeInventoryAction(window::CreativeInventoryAction),
    UpdateSign(serverbound::UpdateSign),
    Spectate(serverbound::Spectate),
}

impl ClientPacket {
    pub fn encode(&self) -> Result<Vec<u8>> {
        match self {
            Self::KeepAlive(p) => p.encode(),
            Self::Chat(p) => p.encode(),
            Self::UseEntity(p) => p.encode(),
            Self::Player(p) => p.encode(),
            Self::Position(p) => p.encode(),
            Self::Look(p) => p.encode(),
            Self::PositionAndLook(p) => p.encode(),
            Self::PlayerDigging(p) => p.encode(),
            Self::BlockPlacement(p) => p.encode(),
            Self::HeldItemChange(p) => p.encode(),
            Self::Animation(p) => p.encode(),
            Self::EntityAction(p) => p.encode(),
            Self::ConfirmTransaction(p) => p.encode(),
            Self::PlayerAbilities(p) => p.encode(),
            Self::TabComplete(p) => p.encode(),
            Self::ClientSettings(p) => p.encode(),
            Self::ClientStatus(p) => p.encode(),
            Self::PluginMessage(p) => p.encode(),
            Self::ClickWindow(p) => p.encode(),
            Self::CloseWindow(p) => p.encode(),
            Self::ResourcePackStatus(p) => p.encode(),
            Self::SteerVehicle(p) => p.encode(),
            Self::CreativeInventory(p) => p.encode(),
            Self::EnchantItem(p) => p.encode(),
            Self::CreativeInventoryAction(p) => p.encode(),
            Self::UpdateSign(p) => p.encode(),
            Self::Spectate(p) => p.encode(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

impl Pose {
    pub fn apply(&self, p: &clientbound::PlayerPositionAndLook) -> Pose {
        use clientbound::{REL_PITCH, REL_X, REL_Y, REL_YAW, REL_Z};
        Pose {
            x: if p.flags & REL_X != 0 {
                self.x + p.x
            } else {
                p.x
            },
            y: if p.flags & REL_Y != 0 {
                self.y + p.y
            } else {
                p.y
            },
            z: if p.flags & REL_Z != 0 {
                self.z + p.z
            } else {
                p.z
            },
            yaw: if p.flags & REL_YAW != 0 {
                self.yaw + p.yaw
            } else {
                p.yaw
            },
            pitch: if p.flags & REL_PITCH != 0 {
                self.pitch + p.pitch
            } else {
                p.pitch
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_world::{BlockState, Column, ColumnPos, Enchantment, ItemStack, Section};

    use super::clientbound as c;
    use super::serverbound as s;
    use super::*;
    use crate::codec::Position;
    use crate::error::Error;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
    }

    #[test]
    fn protocol_47_statistics_packet() {
        let payload = b"\x37\x03\x14achievement.mineWood\x01\x09stat.jump\xac\x02\x1cstat.mineBlock.minecraft.log\x04";
        let statistics = c::Statistics {
            entries: vec![
                ("achievement.mineWood".into(), 1),
                ("stat.jump".into(), 300),
                ("stat.mineBlock.minecraft.log".into(), 4),
            ],
        };
        assert_eq!(
            ClientboundPacket::decode(payload).unwrap(),
            ClientboundPacket::Statistics(statistics.clone()),
        );
        assert_eq!(statistics.encode().unwrap(), payload);
        for invalid in [b"\x37\x81\x20".as_slice(), b"\x37\x01\x09stat.jump"] {
            assert!(ClientboundPacket::decode(invalid).is_err());
        }
        assert_eq!(
            s::ClientStatus {
                action: s::ClientStatus::REQUEST_STATS
            }
            .encode()
            .unwrap(),
            [0x16, 1],
        );
    }
    #[test]
    fn clientbound_round_trips() {
        round_trip(c::KeepAlive { id: 300 });
        round_trip(c::JoinGame {
            entity_id: 7,
            gamemode: 0,
            dimension: -1,
            difficulty: 2,
            max_players: 20,
            level_type: "default".into(),
            reduced_debug_info: true,
        });
        round_trip(c::ChatMessage {
            json: "{\"text\":\"hi\"}".into(),
            position: 1,
        });
        round_trip(c::TimeUpdate {
            world_age: 123456,
            time_of_day: -6000,
        });
        round_trip(c::SpawnPosition {
            position: Position {
                x: -10,
                y: 64,
                z: 99,
            },
        });
        round_trip(c::UpdateHealth {
            health: 20.0,
            food: 18,
            saturation: 4.5,
        });
        round_trip(c::Respawn {
            dimension: 1,
            difficulty: 1,
            gamemode: 2,
            level_type: "flat".into(),
        });
        round_trip(c::PlayerPositionAndLook {
            x: 1.5,
            y: 64.0,
            z: -3.25,
            yaw: 90.0,
            pitch: -10.0,
            flags: 0x1f,
        });
        round_trip(c::HeldItemChange { slot: 4 });
        let pick = crate::slot::reread(ItemStack {
            item: 257,
            count: 1,
            damage: 12,
            enchantments: vec![Enchantment { id: 32, level: 3 }],
            tag_hash: 0,
            raw_tag: None,
            dye: None,
            skull_owner: None,
        });
        round_trip(c::SetSlot {
            window_id: 0,
            slot: 36,
            item: Some(pick.clone()),
        });
        round_trip(c::WindowItems {
            window_id: 0,
            items: vec![None, Some(pick), None],
        });
        round_trip(c::EntityEffect {
            entity_id: 300,
            effect_id: 3,
            amplifier: 1,
            duration: 600,
            hide_particles: true,
        });
        round_trip(c::RemoveEntityEffect {
            entity_id: 300,
            effect_id: 3,
        });
        round_trip(c::BlockChange {
            position: Position { x: 5, y: 70, z: -5 },
            state: BlockState::new(35, 14),
        });
        round_trip(c::BlockBreakAnimation {
            entity_id: 70_000,
            position: Position { x: -5, y: 70, z: 5 },
            stage: 9,
        });
        round_trip(c::BlockBreakAnimation {
            entity_id: 1,
            position: Position { x: 0, y: 0, z: 0 },
            stage: -1,
        });
        round_trip(c::MultiBlockChange {
            chunk_x: -2,
            chunk_z: 3,
            records: vec![
                c::BlockRecord {
                    x: 15,
                    y: 255,
                    z: 0,
                    state: BlockState::new(4095, 15),
                },
                c::BlockRecord {
                    x: 0,
                    y: 0,
                    z: 15,
                    state: BlockState::AIR,
                },
            ],
        });
        round_trip(c::ChangeGameState {
            reason: 3,
            value: 1.0,
        });
        round_trip(c::EntityProperties {
            entity_id: 3,
            properties: vec![c::EntityProperty {
                key: "generic.movementSpeed".into(),
                value: 0.1,
                modifiers: vec![c::AttributeModifier {
                    uuid: 7,
                    amount: 0.3,
                    operation: 2,
                }],
            }],
        });
        round_trip(c::AttachEntity {
            entity_id: 7,
            vehicle_id: -1,
            leash: false,
        });
        round_trip(s::SteerVehicle {
            sideways: -0.98,
            forward: 0.98,
            flags: s::STEER_JUMP | s::STEER_UNMOUNT,
        });
        round_trip(s::CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(1, 64, 0)),
        });
        round_trip(s::CreativeInventoryAction {
            slot: -1,
            item: None,
        });
        round_trip(s::EnchantItem {
            window_id: 3,
            enchantment: 1,
        });
        round_trip(c::SpawnGlobalEntity {
            entity_id: 300,
            kind: 1,
            pos: mako_world::FixedPos {
                x: -64,
                y: 70 * 32,
                z: 96,
            },
        });
        round_trip(c::PluginMessage {
            channel: "MC|Brand".into(),
            data: vec![1, 2, 3],
        });
        round_trip(c::Disconnect {
            reason: "{\"text\":\"bye\"}".into(),
        });
        round_trip(c::SetCompression { threshold: 256 });
        round_trip(c::PlayerAbilities {
            flags: c::ABILITY_FLYING | c::ABILITY_ALLOW_FLYING,
            fly_speed: 0.05,
            walk_speed: 0.1,
        });
        round_trip(c::PlayerAbilities {
            flags: 0xff,
            fly_speed: 0.5,
            walk_speed: 1.5,
        });
        round_trip(c::TabComplete {
            matches: vec!["/gamemode".into(), "/give".into()],
        });
        round_trip(c::TabComplete {
            matches: Vec::new(),
        });
    }

    #[test]
    fn serverbound_round_trips_and_ids() {
        round_trip(s::KeepAlive { id: -5 });
        round_trip(s::Chat {
            message: "hello".into(),
        });
        round_trip(s::Player { on_ground: true });
        round_trip(s::PlayerPosition {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            on_ground: false,
        });
        round_trip(s::PlayerLook {
            yaw: 10.0,
            pitch: 20.0,
            on_ground: true,
        });
        round_trip(s::PlayerPositionAndLook {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            yaw: 4.0,
            pitch: 5.0,
            on_ground: false,
        });
        round_trip(s::HeldItemChange { slot: 8 });
        round_trip(s::Animation);
        let sword = ItemStack {
            item: 267,
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            tag_hash: 0,
            raw_tag: None,
            dye: None,
            skull_owner: None,
        };
        let air = s::PlayerBlockPlacement::in_air(Some(sword.clone()));
        assert_eq!(
            air.encode().unwrap(),
            [
                &[0x08][..],
                &[0xff; 9],
                &[0x01, 0x0b, 0x01, 0, 0, 0, 0, 0, 0]
            ]
            .concat()
        );
        round_trip(air);
        round_trip(s::PlayerBlockPlacement {
            position: Position { x: 0, y: 4, z: 2 },
            face: 2,
            item: Some(sword),
            cursor: [8, 5, 0],
        });
        round_trip(s::PlayerBlockPlacement::in_air(None));
        round_trip(s::PlayerDigging {
            status: s::DigStatus::Finish,
            position: Position {
                x: -3,
                y: 64,
                z: 1025,
            },
            face: 5,
        });
        assert_eq!(
            s::PlayerDigging {
                status: s::DigStatus::Start,
                position: Position { x: 0, y: 4, z: 2 },
                face: 3,
            }
            .encode()
            .unwrap(),
            vec![0x07, 0, 0, 0, 0, 0, 0x10, 0, 0, 2, 3]
        );
        assert!(s::PlayerDigging::decode(&[0x07, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());
        round_trip(s::PlayerDigging {
            status: s::DigStatus::DropItem,
            position: Position { x: 0, y: 0, z: 0 },
            face: 0,
        });
        round_trip(s::PlayerDigging {
            status: s::DigStatus::DropStack,
            position: Position { x: 0, y: 0, z: 0 },
            face: 0,
        });
        assert_eq!(
            s::PlayerDigging {
                status: s::DigStatus::DropItem,
                position: Position { x: 0, y: 0, z: 0 },
                face: 0,
            }
            .encode()
            .unwrap(),
            vec![0x07, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            s::PlayerDigging {
                status: s::DigStatus::DropStack,
                position: Position { x: 0, y: 0, z: 0 },
                face: 0,
            }
            .encode()
            .unwrap(),
            vec![0x07, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        round_trip(s::ConfirmTransaction {
            window_id: 0,
            action: -42,
            accepted: true,
        });
        assert_eq!(
            s::ConfirmTransaction {
                window_id: 0,
                action: -1,
                accepted: true,
            }
            .encode()
            .unwrap(),
            vec![0x0f, 0, 0xff, 0xff, 1]
        );
        round_trip(c::ConfirmTransaction {
            window_id: 0,
            action: -7,
            accepted: false,
        });
        round_trip(s::EntityAction {
            entity_id: 42,
            action: s::EntityActionKind::StartSprinting,
            jump_boost: 0,
        });
        assert_eq!(
            s::EntityAction {
                entity_id: 7,
                action: s::EntityActionKind::StopSneaking,
                jump_boost: 0,
            }
            .encode()
            .unwrap(),
            vec![0x0b, 7, 1, 0]
        );
        assert!(s::EntityAction::decode(&[0x0b, 1, 9, 0]).is_err());
        round_trip(s::TabComplete {
            text: "/give Not".into(),
            looked_at_block: None,
        });
        round_trip(s::TabComplete {
            text: String::new(),
            looked_at_block: Some(Position {
                x: -3,
                y: 64,
                z: 1025,
            }),
        });
        round_trip(s::ClientSettings {
            locale: "en_US".into(),
            view_distance: 8,
            chat_mode: 0,
            chat_colors: true,
            skin_parts: 0x7f,
        });
        round_trip(s::ClientStatus { action: 0 });
        round_trip(s::PlayerAbilities {
            flags: c::ABILITY_FLYING,
            fly_speed: 0.05,
            walk_speed: 0.1,
        });
        round_trip(s::PluginMessage {
            channel: "MC|Brand".into(),
            data: b"mako".to_vec(),
        });
        assert_eq!(s::Animation.encode().unwrap(), vec![0x0a]);
        assert_eq!(s::Player { on_ground: true }.encode().unwrap(), vec![3, 1]);
        assert_eq!(
            s::ClientStatus { action: 0 }.encode().unwrap(),
            vec![0x16, 0]
        );
        assert!(
            s::Chat {
                message: "x".repeat(101)
            }
            .encode()
            .is_err()
        );
    }

    #[test]
    fn entity_properties_wire_bytes_and_limits() {
        let sprint = 0x662a_6b8d_da3e_4c1c_8813_96ea_6097_278d_u128;
        let packet = c::EntityProperties {
            entity_id: 300,
            properties: vec![c::EntityProperty {
                key: "generic.movementSpeed".into(),
                value: 0.10000000149011612,
                modifiers: vec![c::AttributeModifier {
                    uuid: sprint,
                    amount: 0.30000001192092896,
                    operation: 2,
                }],
            }],
        };
        let mut expected = vec![0x20, 0xac, 0x02, 0, 0, 0, 1, 21];
        expected.extend_from_slice(b"generic.movementSpeed");
        expected.extend_from_slice(&0.10000000149011612f64.to_be_bytes());
        expected.push(1);
        expected.extend_from_slice(&sprint.to_be_bytes());
        expected.extend_from_slice(&0.30000001192092896f64.to_be_bytes());
        expected.push(2);
        assert_eq!(packet.encode().unwrap(), expected);
        assert_eq!(
            ClientboundPacket::decode(&expected).unwrap(),
            ClientboundPacket::EntityProperties(packet)
        );
        for len in 1..expected.len() {
            assert!(c::EntityProperties::decode(&expected[..len]).is_err());
        }
        let many = [0x20, 1, 0x7f, 0xff, 0xff, 0xff];
        assert!(matches!(
            c::EntityProperties::decode(&many),
            Err(Error::TooManyEntries { .. })
        ));
        assert!(c::EntityProperties::decode(&[0x20, 1, 0xff, 0xff, 0xff, 0xff]).is_err());
        let mut lots = vec![0x20, 1, 0, 0, 0x01, 0];
        for _ in 0..256 {
            lots.extend_from_slice(&[1, b'k']);
            lots.extend_from_slice(&1.0f64.to_be_bytes());
            lots.push(0);
        }
        let ClientboundPacket::EntityProperties(decoded) =
            ClientboundPacket::decode(&lots).unwrap()
        else {
            panic!("not entity properties");
        };
        assert_eq!(decoded.properties.len(), 256);
        let mut long_key = vec![0x20, 1, 0, 0, 0, 1, 65];
        long_key.extend([b'a'; 65]);
        assert!(c::EntityProperties::decode(&long_key).is_err());
    }

    #[test]
    fn sign_and_spectate_use_the_1_8_wire_format() {
        let sign = s::UpdateSign {
            position: Position { x: 0, y: 4, z: 2 },
            lines: ["\"a\"".into(), "\"\"".into(), "\"\"".into(), "\"\"".into()],
        };
        let bytes = ClientPacket::UpdateSign(sign.clone()).encode().unwrap();
        assert_eq!(
            bytes,
            [
                &[0x12, 0, 0, 0, 0, 0x10, 0, 0, 2][..],
                &[3, b'"', b'a', b'"'],
                &[2, b'"', b'"'],
                &[2, b'"', b'"'],
                &[2, b'"', b'"'],
            ]
            .concat()
        );
        round_trip(sign);
        assert!(
            s::UpdateSign {
                position: Position { x: 0, y: 0, z: 0 },
                lines: std::array::from_fn(|_| "a".repeat(s::MAX_SIGN_LINE_CHARS + 1)),
            }
            .encode()
            .is_err()
        );
        let spectate = s::Spectate {
            target: 0x0011_2233_4455_6677_8899_aabb_ccdd_eeff,
        };
        let bytes = ClientPacket::Spectate(spectate).encode().unwrap();
        assert_eq!(bytes[0], 0x18);
        assert_eq!(&bytes[1..], &spectate.target.to_be_bytes());
        round_trip(spectate);
        assert!(s::Spectate::decode(&bytes[..16]).is_err());
    }

    #[test]
    fn resource_pack_status_matches_java_wire_values() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        for (status, id) in [
            (s::ResourcePackResult::SuccessfullyLoaded, 0),
            (s::ResourcePackResult::Declined, 1),
            (s::ResourcePackResult::FailedDownload, 2),
            (s::ResourcePackResult::Accepted, 3),
        ] {
            let packet = s::ResourcePackStatus {
                hash: hash.into(),
                status,
            };
            let mut wire = [0x19, 40].to_vec();
            wire.extend_from_slice(hash.as_bytes());
            wire.push(id);
            assert_eq!(
                ClientPacket::ResourcePackStatus(packet.clone())
                    .encode()
                    .unwrap(),
                wire
            );
            assert_eq!(s::ResourcePackStatus::decode(&wire).unwrap(), packet);
        }
        assert!(s::ResourcePackStatus::decode(&[0x19, 0, 4]).is_err());
    }

    #[test]
    fn resource_pack_send_is_dispatched() {
        let wire = b"\x48\x15https://example/p.zip\x00";
        let request = c::ResourcePackSend {
            url: "https://example/p.zip".into(),
            hash: String::new(),
        };
        assert_eq!(request.encode().unwrap(), wire);
        assert_eq!(
            ClientboundPacket::decode(wire).unwrap(),
            ClientboundPacket::ResourcePackSend(request)
        );
        let mut oversized_hash = b"\x48\x00\x29".to_vec();
        oversized_hash.extend([b'a'; 41]);
        assert!(ClientboundPacket::decode(&oversized_hash).is_err());
    }

    #[test]
    fn known_wire_bytes() {
        assert_eq!(c::KeepAlive { id: 1 }.encode().unwrap(), vec![0x00, 1]);
        assert_eq!(
            c::BlockChange {
                position: Position { x: 0, y: 0, z: 0 },
                state: BlockState::new(1, 0),
            }
            .encode()
            .unwrap(),
            vec![0x23, 0, 0, 0, 0, 0, 0, 0, 0, 16]
        );
        assert_eq!(
            c::BlockBreakAnimation {
                entity_id: 300,
                position: Position { x: 0, y: 0, z: 0 },
                stage: 4,
            }
            .encode()
            .unwrap(),
            vec![0x25, 0xAC, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 4]
        );
        assert_eq!(
            c::BlockBreakAnimation::decode(&[0x25, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF])
                .unwrap()
                .stage,
            -1
        );
        assert!(matches!(
            c::BlockBreakAnimation::decode(&[0x25, 5, 0, 0, 0]),
            Err(Error::UnexpectedEof)
        ));
        assert_eq!(
            s::HeldItemChange { slot: 2 }.encode().unwrap(),
            vec![0x09, 0, 2]
        );
    }

    #[test]
    fn player_abilities_wire_bytes_and_limits() {
        let bytes = vec![0x39, 0x06, 0x3d, 0x4c, 0xcc, 0xcd, 0x3d, 0xcc, 0xcc, 0xcd];
        let packet = c::PlayerAbilities {
            flags: c::ABILITY_FLYING | c::ABILITY_ALLOW_FLYING,
            fly_speed: 0.05,
            walk_speed: 0.1,
        };
        assert_eq!(packet.encode().unwrap(), bytes);
        assert_eq!(c::PlayerAbilities::decode(&bytes).unwrap(), packet);
        assert_eq!(
            ClientboundPacket::decode(&bytes).unwrap(),
            ClientboundPacket::PlayerAbilities(packet)
        );
        let sent = s::PlayerAbilities {
            flags: c::ABILITY_FLYING,
            fly_speed: 0.05,
            walk_speed: 0.1,
        };
        let sent_bytes = vec![0x13, 0x02, 0x3d, 0x4c, 0xcc, 0xcd, 0x3d, 0xcc, 0xcc, 0xcd];
        assert_eq!(sent.encode().unwrap(), sent_bytes);
        assert_eq!(s::PlayerAbilities::decode(&sent_bytes).unwrap(), sent);
        assert_eq!(
            ClientPacket::PlayerAbilities(sent).encode().unwrap(),
            sent_bytes
        );
        for len in 1..bytes.len() {
            assert!(matches!(
                c::PlayerAbilities::decode(&bytes[..len]),
                Err(Error::UnexpectedEof)
            ));
            assert!(matches!(
                s::PlayerAbilities::decode(&sent_bytes[..len]),
                Err(Error::UnexpectedEof)
            ));
        }
        let mut trailing = bytes;
        trailing.push(0);
        assert!(matches!(
            c::PlayerAbilities::decode(&trailing),
            Err(Error::TrailingBytes(1))
        ));
        let mut trailing = sent_bytes;
        trailing.push(0);
        assert!(matches!(
            s::PlayerAbilities::decode(&trailing),
            Err(Error::TrailingBytes(1))
        ));
    }

    #[test]
    fn multi_block_change_limits() {
        let mut bytes = vec![0x22];
        bytes.extend_from_slice(&[0; 8]);
        crate::codec::write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            c::MultiBlockChange::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        let mut bytes = vec![0x22];
        bytes.extend_from_slice(&[0; 8]);
        crate::codec::write_var_int(&mut bytes, -1);
        assert!(matches!(
            c::MultiBlockChange::decode(&bytes),
            Err(Error::NegativeLength(-1))
        ));
        let mut bytes = vec![0x22];
        bytes.extend_from_slice(&[0; 8]);
        crate::codec::write_var_int(&mut bytes, 1);
        bytes.extend_from_slice(&[0, 0]);
        crate::codec::write_var_int(&mut bytes, 70_000);
        assert!(matches!(
            c::MultiBlockChange::decode(&bytes),
            Err(Error::InvalidBlockState(70_000))
        ));
        let mut bytes = vec![0x22];
        bytes.extend_from_slice(&[0; 8]);
        crate::codec::write_var_int(&mut bytes, 60_000);
        assert!(matches!(
            c::MultiBlockChange::decode(&bytes),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn bulk_limits() {
        let mut bytes = vec![0x26, 1];
        crate::codec::write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            c::MapChunkBulk::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        let mut bytes = vec![0x26, 1, 1];
        bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(matches!(
            c::MapChunkBulk::decode(&bytes),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn chunk_data_declared_length_is_bounded() {
        let mut bytes = vec![0x21];
        bytes.extend_from_slice(&[0; 8]);
        bytes.extend_from_slice(&[1, 0, 1]);
        crate::codec::write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            c::ChunkData::decode(&bytes),
            Err(Error::ArrayTooLong { .. })
        ));
    }

    #[test]
    fn unload_is_ground_up_with_empty_mask() {
        let unload = c::ChunkData {
            x: 1,
            z: 2,
            ground_up: true,
            mask: 0,
            data: Vec::new(),
        };
        assert!(unload.is_unload());
        assert_eq!(unload.pos(), ColumnPos { x: 1, z: 2 });
        round_trip(unload);
    }

    #[test]
    fn chunk_packets_without_their_data_do_not_fail() {
        // strafepvp.cc sends a ground-up column with one section in the mask and no data.
        let short = |ground_up| c::ChunkData {
            x: 0,
            z: 0,
            ground_up,
            mask: 1,
            data: Vec::new(),
        };
        assert!(short(true).column(true).is_err());
        let loaded = short(true).column_or_empty(true).unwrap().unwrap();
        assert!(loaded.sections.iter().all(Option::is_none));
        assert!(short(false).column_or_empty(true).unwrap().is_none());
    }

    #[test]
    fn chunk_packets_decode_columns() {
        let mut column = Column::empty();
        let mut section = Section::empty();
        section.set(1, 2, 3, BlockState::new(57, 0));
        column.sections[5] = Some(section);
        let pos = ColumnPos { x: -3, z: 4 };

        let packet = c::ChunkData::from_column(pos, &column, true, true);
        round_trip(packet.clone());
        let decoded = packet.column(true).unwrap();
        assert_eq!(
            decoded.sections[5].as_ref().unwrap().get(1, 2, 3),
            BlockState::new(57, 0)
        );
        assert!(packet.column(false).is_err());

        let bulk = c::MapChunkBulk::from_columns(
            false,
            &[
                (pos, column.clone()),
                (ColumnPos { x: 0, z: 0 }, Column::empty()),
            ],
        )
        .unwrap();
        round_trip(bulk.clone());
        let columns = bulk.columns().unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].0, pos);
        assert!(columns[1].1.sections.iter().all(Option::is_none));

        let mut bad = bulk;
        bad.data.push(0);
        assert!(matches!(bad.columns(), Err(Error::TrailingBytes(1))));
    }

    #[test]
    fn entity_packets_round_trip() {
        use mako_world::FixedPos;
        let pos = FixedPos {
            x: -48,
            y: 2048,
            z: 160,
        };
        round_trip(c::SpawnPlayer {
            entity_id: 12,
            uuid: 0x0123_4567_89ab_cdef_0011_2233_4455_6677,
            pos,
            yaw: -64,
            pitch: 10,
            current_item: 276,
            metadata: vec![0x00, 0x00, 0x7f],
        });
        round_trip(c::SpawnObject {
            entity_id: 3,
            kind: 60,
            pos,
            pitch: 0,
            yaw: 1,
            data: 12,
            velocity: Some([100, -200, 300]),
        });
        round_trip(c::SpawnObject {
            entity_id: 4,
            kind: 2,
            pos,
            pitch: 0,
            yaw: 0,
            data: 0,
            velocity: None,
        });
        round_trip(c::SpawnMob {
            entity_id: 5,
            kind: 54,
            pos,
            yaw: 2,
            pitch: 3,
            head_yaw: 4,
            velocity: [0, 0, 0],
            metadata: vec![0x7f],
        });
        round_trip(c::AttachEntity {
            entity_id: 4,
            vehicle_id: 9,
            leash: true,
        });
        round_trip(c::SpawnPainting {
            entity_id: 6,
            title: "Kebab".into(),
            position: crate::codec::Position {
                x: -5,
                y: 70,
                z: 12,
            },
            direction: 2,
        });
        round_trip(c::SpawnExperienceOrb {
            entity_id: 7,
            pos,
            count: 17,
        });
        round_trip(c::EntityVelocity {
            entity_id: 9,
            velocity: [-8000, 3200, 0],
        });
        round_trip(c::EntityEquipment {
            entity_id: 300,
            slot: 4,
            item: Some(ItemStack::new(310, 1, 20)),
        });
        round_trip(c::EntityEquipment {
            entity_id: 1,
            slot: 0,
            item: None,
        });
        round_trip(c::DestroyEntities {
            entity_ids: vec![1, 300, -5],
        });
        round_trip(c::EntityRelativeMove {
            entity_id: 1,
            delta: [-128, 0, 127],
            on_ground: true,
        });
        round_trip(c::EntityLook {
            entity_id: 1,
            yaw: 64,
            pitch: -32,
            on_ground: false,
        });
        round_trip(c::EntityLookAndRelativeMove {
            entity_id: 1,
            delta: [1, 2, 3],
            yaw: 4,
            pitch: 5,
            on_ground: true,
        });
        round_trip(c::EntityTeleport {
            entity_id: 1,
            pos,
            yaw: 0,
            pitch: 0,
            on_ground: true,
        });
        round_trip(c::SetExperience {
            bar: 0.5,
            level: 30,
            total: 1395,
        });
        round_trip(c::EntityHeadLook {
            entity_id: 1,
            head_yaw: -1,
        });
        round_trip(c::Explosion {
            x: 1.5,
            y: 64.0,
            z: -2.5,
            radius: 4.0,
            records: vec![[0, 0, 0], [-1, 2, 3]],
            player_motion: [0.25, 0.5, -0.125],
        });
    }

    #[test]
    fn equipment_wire_bytes_and_bad_data() {
        assert_eq!(
            c::EntityEquipment {
                entity_id: 2,
                slot: 3,
                item: Some(ItemStack::new(307, 1, 5)),
            }
            .encode()
            .unwrap(),
            vec![0x04, 2, 0, 3, 0x01, 0x33, 1, 0, 5, 0]
        );
        assert_eq!(
            c::EntityEquipment::decode(&[0x04, 2, 0, 1, 0xff, 0xff]).unwrap(),
            c::EntityEquipment {
                entity_id: 2,
                slot: 1,
                item: None
            }
        );
        assert!(c::EntityEquipment::decode(&[0x04, 2, 0]).is_err());
        assert!(c::EntityEquipment::decode(&[0x04, 2, 0, 1, 0x01, 0x33, 1]).is_err());
        let mut deep = vec![0x04, 2, 0, 0, 0x01, 0x16, 1, 0, 0, 10, 0, 0];
        for _ in 0..600 {
            deep.extend([10, 0, 1, b'a']);
        }
        assert!(c::EntityEquipment::decode(&deep).is_err());
        let decoded = ClientboundPacket::decode(&[0x04, 2, 0, 1, 0xff, 0xff]).unwrap();
        assert!(matches!(decoded, ClientboundPacket::EntityEquipment(_)));
    }

    #[test]
    fn entity_wire_bytes() {
        assert_eq!(
            c::EntityVelocity {
                entity_id: 1,
                velocity: [1, -1, 256],
            }
            .encode()
            .unwrap(),
            vec![0x12, 1, 0, 1, 0xff, 0xff, 1, 0]
        );
        assert_eq!(
            c::EntityRelativeMove {
                entity_id: 2,
                delta: [-1, 0, 1],
                on_ground: true,
            }
            .encode()
            .unwrap(),
            vec![0x15, 2, 0xff, 0, 1, 1]
        );
        let mut object = vec![0x0e, 7, 60];
        object.extend_from_slice(&[0; 12]);
        object.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let decoded = c::SpawnObject::decode(&object).unwrap();
        assert_eq!(decoded.velocity, None);
        assert!(c::SpawnObject::decode(&[object.as_slice(), &[0]].concat()).is_err());
    }

    #[test]
    fn entity_packet_limits() {
        let mut bytes = vec![0x13];
        crate::codec::write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            c::DestroyEntities::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        let mut bytes = vec![0x13];
        crate::codec::write_var_int(&mut bytes, -1);
        assert!(matches!(
            c::DestroyEntities::decode(&bytes),
            Err(Error::NegativeLength(-1))
        ));
        let mut bytes = vec![0x27];
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&i32::MAX.to_be_bytes());
        assert!(matches!(
            c::Explosion::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        let mut bytes = vec![0x27];
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&(-1i32).to_be_bytes());
        assert!(matches!(
            c::Explosion::decode(&bytes),
            Err(Error::NegativeLength(-1))
        ));
        let mut bytes = vec![0x27];
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(&1000i32.to_be_bytes());
        assert!(matches!(
            c::Explosion::decode(&bytes),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn explosion_offsets_truncate_toward_zero() {
        let explosion = c::Explosion {
            x: -1.5,
            y: 64.9,
            z: 2.5,
            radius: 3.0,
            records: vec![[0, 0, 0], [-1, 1, -2]],
            player_motion: [0.0; 3],
        };
        let blocks: Vec<_> = explosion.affected_blocks().collect();
        assert_eq!(blocks, vec![(-1, 64, 2), (-2, 65, 0)]);
    }

    #[test]
    fn use_entity_encodes_each_action() {
        assert_eq!(
            s::UseEntity {
                target: 5,
                action: s::UseAction::Attack,
            }
            .encode()
            .unwrap(),
            vec![0x02, 5, 1]
        );
        round_trip(s::UseEntity {
            target: 300,
            action: s::UseAction::Interact,
        });
        round_trip(s::UseEntity {
            target: -1,
            action: s::UseAction::InteractAt {
                x: 0.5,
                y: 1.0,
                z: -0.25,
            },
        });
        assert!(matches!(
            s::UseEntity::decode(&[0x02, 1, 3]),
            Err(Error::InvalidUseAction(3))
        ));
    }

    #[test]
    fn tab_complete_wire_and_limits() {
        assert_eq!(
            s::TabComplete {
                text: "ab".into(),
                looked_at_block: None,
            }
            .encode()
            .unwrap(),
            vec![0x14, 2, b'a', b'b', 0]
        );
        assert_eq!(
            s::TabComplete {
                text: String::new(),
                looked_at_block: Some(Position { x: 0, y: 4, z: 2 }),
            }
            .encode()
            .unwrap(),
            vec![0x14, 0, 1, 0, 0, 0, 0, 0x10, 0, 0, 2]
        );
        assert_eq!(
            c::TabComplete {
                matches: vec!["ab".into(), "c".into()],
            }
            .encode()
            .unwrap(),
            vec![0x3a, 2, 2, b'a', b'b', 1, b'c']
        );
        assert!(matches!(
            ClientboundPacket::decode(&[0x3a, 1, 1, b'a']).unwrap(),
            ClientboundPacket::TabComplete(_)
        ));
        assert!(s::TabComplete::decode(&[0x14, 5, b'a']).is_err());
        assert!(s::TabComplete::decode(&[0x14, 0, 1, 0, 0]).is_err());
        assert!(
            s::TabComplete {
                text: "x".repeat(32768),
                looked_at_block: None,
            }
            .encode()
            .is_err()
        );

        let mut bytes = vec![0x3a];
        crate::codec::write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            c::TabComplete::decode(&bytes),
            Err(Error::TooManyEntries { .. })
        ));
        let mut bytes = vec![0x3a];
        crate::codec::write_var_int(&mut bytes, -1);
        assert!(matches!(
            c::TabComplete::decode(&bytes),
            Err(Error::NegativeLength(-1))
        ));
        let mut bytes = vec![0x3a];
        crate::codec::write_var_int(&mut bytes, 2);
        bytes.extend_from_slice(&[1, b'a']);
        assert!(matches!(
            c::TabComplete::decode(&bytes),
            Err(Error::UnexpectedEof)
        ));
        let mut bytes = vec![0x3a, 1];
        crate::codec::write_var_int(&mut bytes, i32::MAX);
        assert!(matches!(
            c::TabComplete::decode(&bytes),
            Err(Error::StringTooLong { .. })
        ));
        let mut trailing = c::TabComplete {
            matches: vec!["a".into()],
        }
        .encode()
        .unwrap();
        trailing.push(0);
        assert!(matches!(
            c::TabComplete::decode(&trailing),
            Err(Error::TrailingBytes(1))
        ));
        assert!(
            c::TabComplete {
                matches: vec![String::new(); c::MAX_TAB_MATCHES + 1],
            }
            .encode()
            .is_err()
        );
        assert!(
            c::TabComplete {
                matches: vec!["x".repeat(32768)],
            }
            .encode()
            .is_err()
        );
        round_trip(c::TabComplete {
            matches: vec!["x".into(); c::MAX_TAB_MATCHES],
        });
    }

    #[test]
    fn unknown_ids_are_skipped() {
        let payload = [0x7f, 1, 2, 3];
        assert_eq!(
            ClientboundPacket::decode(&payload).unwrap(),
            ClientboundPacket::Unknown(0x7f)
        );
        assert_eq!(
            ClientboundPacket::decode(&c::KeepAlive { id: 9 }.encode().unwrap()).unwrap(),
            ClientboundPacket::KeepAlive(c::KeepAlive { id: 9 })
        );
        assert!(ClientboundPacket::decode(&[]).is_err());
    }

    #[test]
    fn known_packet_with_bad_body_errors() {
        assert!(ClientboundPacket::decode(&[0x01, 0, 0]).is_err());
    }

    #[test]
    fn relative_flags() {
        let base = Pose {
            x: 10.0,
            y: 64.0,
            z: -4.0,
            yaw: 90.0,
            pitch: 10.0,
        };
        let packet = |flags| c::PlayerPositionAndLook {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            yaw: 4.0,
            pitch: 5.0,
            flags,
        };
        let absolute = base.apply(&packet(0));
        assert_eq!(
            absolute,
            Pose {
                x: 1.0,
                y: 2.0,
                z: 3.0,
                yaw: 4.0,
                pitch: 5.0
            }
        );
        let all = base.apply(&packet(0x1f));
        assert_eq!(
            all,
            Pose {
                x: 11.0,
                y: 66.0,
                z: -1.0,
                yaw: 94.0,
                pitch: 15.0
            }
        );
        let some = base.apply(&packet(c::REL_X | c::REL_PITCH));
        assert_eq!(
            some,
            Pose {
                x: 11.0,
                y: 2.0,
                z: 3.0,
                yaw: 4.0,
                pitch: 15.0
            }
        );
        let some = base.apply(&packet(c::REL_Y | c::REL_Z | c::REL_YAW));
        assert_eq!(
            some,
            Pose {
                x: 1.0,
                y: 66.0,
                z: -1.0,
                yaw: 94.0,
                pitch: 5.0
            }
        );
    }

    #[test]
    fn movement_and_inventory_packets_use_the_1_8_ids() {
        assert_eq!(
            s::SteerVehicle {
                sideways: 0.0,
                forward: 1.0,
                flags: 2
            }
            .encode()
            .unwrap(),
            vec![0x0c, 0, 0, 0, 0, 0x3f, 0x80, 0, 0, 2]
        );
        assert_eq!(
            s::PlayerAbilities {
                flags: 2,
                fly_speed: 0.0,
                walk_speed: 0.0
            }
            .encode()
            .unwrap()[..2],
            [0x13, 2]
        );
        assert_eq!(
            s::EnchantItem {
                window_id: 5,
                enchantment: 2
            }
            .encode()
            .unwrap(),
            vec![0x11, 5, 2]
        );
        assert_eq!(
            s::CreativeInventoryAction {
                slot: 36,
                item: None
            }
            .encode()
            .unwrap(),
            vec![0x10, 0, 36, 0xff, 0xff]
        );
        assert_eq!(
            c::AttachEntity {
                entity_id: 1,
                vehicle_id: 2,
                leash: false
            }
            .encode()
            .unwrap(),
            vec![0x1b, 0, 0, 0, 1, 0, 0, 0, 2, 0]
        );
    }
}
