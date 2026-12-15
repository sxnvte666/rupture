use std::sync::Arc;

use glam::DVec3;
use mako_assets::MinecraftDir;
use mako_audio::{Audio, Category, Listener, PlayRequest, Volumes};
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::{LevelEvent, Sound, SoundEntity, StopSound};
use mako_protocol::v774::play::clientbound::Explosion;
use mako_world_v774::{BlockRegistry, SoundEventRegistry};

use crate::v774_game::VERSION_ID;

// vanilla plays a broken block at (group volume + 1) / 2 and group pitch * 0.8;
// nearly every modern group is volume 1.0 / pitch 1.0.
const BREAK_VOLUME: f32 = 1.0;
const BREAK_PITCH: f32 = 0.8;
const EXPLOSION_VOLUME: f32 = 4.0;
const LEVEL_EVENT_BLOCK_BREAK: i32 = 2001;
const SOURCE_VOICE: i32 = 9;
const SOURCE_UI: i32 = 10;
const PICKUP_EVENT: &str = "entity.item.pickup";
const PICKUP_VOLUME: f32 = 0.2;
const THUNDER_EVENT: &str = "entity.lightning_bolt.thunder";
const THUNDER_VOLUME: f32 = 10_000.0;
const THUNDER_PITCH: f32 = 0.8;
const IMPACT_EVENT: &str = "entity.lightning_bolt.impact";
const IMPACT_VOLUME: f32 = 2.0;
const IMPACT_PITCH: f32 = 0.5;

pub struct Sounds {
    audio: Audio,
    events: SoundEventRegistry,
    rng: u64,
    volumes: Arc<Volumes>,
    // Narrator/Voice and UI have no mixer category; their sliders scale the
    // request volume instead.
    voice: f32,
    ui: f32,
}

impl Sounds {
    pub fn start() -> Self {
        let volumes = Arc::new(Volumes::default());
        let mut events = SoundEventRegistry::empty();
        let audio = match MinecraftDir::locate() {
            Ok(dir) => {
                match dir
                    .registries_report_path(VERSION_ID)
                    .map(|path| SoundEventRegistry::from_file(&path))
                {
                    Some(Ok(registry)) => events = registry,
                    Some(Err(error)) => log::warn!("sound events: {error}"),
                    None => log::warn!(
                        "sound events: no registries report for {VERSION_ID}, registry sound ids stay silent"
                    ),
                }
                match dir
                    .asset_index_for_version(VERSION_ID)
                    .and_then(|index| dir.asset_store(&index))
                {
                    Ok(store) => Audio::start(store, volumes.clone()),
                    Err(error) => {
                        log::warn!("1.21.11 sound is off: {error:#}");
                        Audio::silent(volumes.clone())
                    }
                }
            }
            Err(error) => {
                log::warn!("1.21.11 sound is off: {error:#}");
                Audio::silent(volumes.clone())
            }
        };
        Self {
            audio,
            events,
            rng: 0x9E37_79B9_7F4A_7C15,
            volumes,
            voice: 1.0,
            ui: 1.0,
        }
    }

    /// Applies the Music & Sounds sliders.
    pub fn set_volumes(&mut self, options: &crate::game_options::GameOptions) {
        use crate::v774_settings::{Setting, VOLUMES};
        for (setting, category) in VOLUMES {
            if let Some(category) = category {
                self.volumes.set(category, options.modern.get(setting));
            }
        }
        self.voice = options.modern.get(Setting::VolumeVoice);
        self.ui = options.modern.get(Setting::VolumeUi);
    }

    fn source_scale(&self, source: i32) -> f32 {
        match source {
            SOURCE_VOICE => self.voice,
            SOURCE_UI => self.ui,
            _ => 1.0,
        }
    }

    pub fn set_listener(&self, position: DVec3, yaw_degrees: f32) {
        self.audio.set_listener(Listener {
            x: position.x,
            y: position.y,
            z: position.z,
            yaw: yaw_degrees,
        });
    }

    fn resolve<'a>(&'a self, sound: &'a SoundHolder) -> Option<(&'a str, Option<f32>)> {
        match sound {
            SoundHolder::Registry(id) => self.events.name(*id).map(|name| (name, None)),
            SoundHolder::Direct(custom) => valid_resource_location(&custom.name)
                .then_some((custom.name.as_str(), custom.fixed_range)),
        }
    }

    fn play(&self, request: PlayRequest) {
        self.audio.play_request(request);
    }

    fn request(
        name: &str,
        source: i32,
        at: [f64; 3],
        volume: f32,
        pitch: f32,
        seed: i64,
        range: Option<f32>,
    ) -> PlayRequest {
        PlayRequest {
            event: name.to_string(),
            at: Some(at),
            volume,
            pitch,
            category: Some(category(source)),
            seed: Some(seed),
            range,
        }
    }

    pub fn on_sound(&self, packet: &Sound) {
        let Some((name, range)) = self.resolve(&packet.sound) else {
            return;
        };
        let at = [
            f64::from(packet.x) / 8.0,
            f64::from(packet.y) / 8.0,
            f64::from(packet.z) / 8.0,
        ];
        self.play(Self::request(
            name,
            packet.source,
            at,
            packet.volume * self.source_scale(packet.source),
            packet.pitch,
            packet.seed,
            range,
        ));
    }

    pub fn on_entity_sound(&self, packet: &SoundEntity, at: Option<[f64; 3]>) {
        let Some(at) = at else {
            return;
        };
        let Some((name, range)) = self.resolve(&packet.sound) else {
            return;
        };
        self.play(Self::request(
            name,
            packet.source,
            at,
            packet.volume * self.source_scale(packet.source),
            packet.pitch,
            packet.seed,
            range,
        ));
    }

    pub fn on_stop_sound(&self, packet: &StopSound) {
        self.audio
            .stop_sound(packet.source.map(category), packet.sound.as_deref());
    }

    pub fn on_explosion(&mut self, packet: &Explosion) {
        let pitch = (1.0 + (self.roll() - self.roll()) * 0.2) * 0.7;
        let Some((name, range)) = self.resolve(&packet.sound) else {
            return;
        };
        self.play(PlayRequest {
            event: name.to_string(),
            at: Some(packet.center),
            volume: EXPLOSION_VOLUME,
            pitch,
            category: Some(Category::Block),
            seed: None,
            range,
        });
    }

    /// The soft pop of an item flying into a player's inventory.
    pub fn on_item_pickup(&mut self, at: [f64; 3]) {
        let pitch = pickup_pitch(self.roll(), self.roll());
        self.play(PlayRequest {
            event: PICKUP_EVENT.to_string(),
            at: Some(at),
            volume: PICKUP_VOLUME,
            pitch,
            category: Some(Category::Player),
            seed: None,
            range: None,
        });
    }

    /// A weather sound the client makes itself (rain falling).
    pub fn play_weather(&self, event: &str, at: [f64; 3], volume: f32, pitch: f32) {
        self.play(PlayRequest {
            event: event.to_string(),
            at: Some(at),
            volume,
            pitch,
            category: Some(Category::Weather),
            seed: None,
            range: None,
        });
    }

    /// The thunder clap and the impact crack of a lightning bolt at `at`.
    pub fn thunder(&mut self, at: [f64; 3]) {
        let pitch = THUNDER_PITCH + self.roll() * 0.2;
        self.play_weather(THUNDER_EVENT, at, THUNDER_VOLUME, pitch);
        let pitch = IMPACT_PITCH + self.roll() * 0.2;
        self.play_weather(IMPACT_EVENT, at, IMPACT_VOLUME, pitch);
    }

    pub fn on_level_event(&self, packet: &LevelEvent, registry: &BlockRegistry) {
        if packet.event != LEVEL_EVENT_BLOCK_BREAK {
            return;
        }
        let Some(event) = break_event(registry, packet.data as u32) else {
            return;
        };
        let at = [
            f64::from(packet.location.x) + 0.5,
            f64::from(packet.location.y) + 0.5,
            f64::from(packet.location.z) + 0.5,
        ];
        self.play(PlayRequest {
            event,
            at: Some(at),
            volume: BREAK_VOLUME,
            pitch: BREAK_PITCH,
            category: Some(Category::Block),
            seed: None,
            range: None,
        });
    }

    fn roll(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }
}

// protocol sound source ids: 0 master, 1 music, 2 record, 3 weather, 4 block,
// 5 hostile, 6 neutral, 7 player, 8 ambient, 9 voice, 10 ui; the mixer has no
// voice/ui sliders, so they fall through to master like 0.
fn category(source: i32) -> Category {
    match source {
        1 => Category::Music,
        2 => Category::Record,
        3 => Category::Weather,
        4 => Category::Block,
        5 => Category::Hostile,
        6 => Category::Neutral,
        7 => Category::Player,
        8 => Category::Ambient,
        _ => Category::Master,
    }
}

fn valid_resource_location(name: &str) -> bool {
    let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let small = |b: u8| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-');
    !namespace.is_empty()
        && namespace.bytes().all(small)
        && !path.is_empty()
        && path.bytes().all(|b| small(b) || b == b'/')
}

/// Between 0.6 and 3.4, most often near 2.
fn pickup_pitch(a: f32, b: f32) -> f32 {
    ((a - b) * 0.7 + 1.0) * 2.0
}

fn break_event(registry: &BlockRegistry, state: u32) -> Option<String> {
    let short = registry.short_name(state)?;
    let group = sound_group(short)?;
    Some(format!("block.{group}.break"))
}

// Best-effort mapping from block names to vanilla sound groups, mirroring the
// 1.8.9 sound-type tables; unknown blocks fall back to stone.
fn sound_group(name: &str) -> Option<&'static str> {
    match name {
        "air" | "cave_air" | "void_air" | "water" | "lava" | "bubble_column" | "fire"
        | "soul_fire" | "nether_portal" | "end_portal" | "end_gateway" | "light" | "barrier"
        | "structure_void" | "moving_piston" | "piston_head" => return None,
        "amethyst_cluster" => return Some("amethyst_cluster"),
        "large_amethyst_bud" => return Some("large_amethyst_bud"),
        "medium_amethyst_bud" => return Some("medium_amethyst_bud"),
        "small_amethyst_bud" => return Some("small_amethyst_bud"),
        "amethyst_block" | "budding_amethyst" => return Some("amethyst_block"),
        "ancient_debris" => return Some("ancient_debris"),
        "anvil" | "chipped_anvil" | "damaged_anvil" => return Some("anvil"),
        "azalea" => return Some("azalea"),
        "flowering_azalea" => return Some("flowering_azalea"),
        "azalea_leaves" | "flowering_azalea_leaves" => return Some("azalea_leaves"),
        "cherry_leaves" => return Some("cherry_leaves"),
        "cherry_sapling" => return Some("cherry_sapling"),
        "bamboo" => return Some("bamboo"),
        "bamboo_sapling" => return Some("bamboo_sapling"),
        "bamboo_hanging_sign" => return Some("bamboo_wood_hanging_sign"),
        "cherry_hanging_sign" => return Some("cherry_wood_hanging_sign"),
        "crimson_hanging_sign" | "warped_hanging_sign" => {
            return Some("nether_wood_hanging_sign");
        }
        "basalt" | "polished_basalt" | "smooth_basalt" => return Some("basalt"),
        "bone_block" => return Some("bone_block"),
        "cactus_flower" => return Some("cactus_flower"),
        "calcite" => return Some("calcite"),
        "cave_vines" | "cave_vines_plant" => return Some("cave_vines"),
        "chain" | "iron_chain" => return Some("chain"),
        "chiseled_bookshelf" => return Some("chiseled_bookshelf"),
        "cobweb" => return Some("cobweb"),
        "creaking_heart" => return Some("creaking_heart"),
        "crimson_roots" | "warped_roots" => return Some("roots"),
        "wheat" | "carrots" | "potatoes" | "beetroots" => return Some("crop"),
        "decorated_pot" => return Some("decorated_pot"),
        "dried_ghast" => return Some("dried_ghast"),
        "dripstone_block" => return Some("dripstone_block"),
        "pointed_dripstone" => return Some("pointed_dripstone"),
        "frogspawn" => return Some("frogspawn"),
        "crimson_fungus" | "warped_fungus" => return Some("fungus"),
        "gilded_blackstone" => return Some("gilded_blackstone"),
        "hanging_roots" => return Some("hanging_roots"),
        "heavy_core" => return Some("heavy_core"),
        "honey_block" => return Some("honey_block"),
        "ladder" => return Some("ladder"),
        "lantern" | "soul_lantern" => return Some("lantern"),
        "leaf_litter" => return Some("leaf_litter"),
        "lodestone" => return Some("lodestone"),
        "muddy_mangrove_roots" => return Some("muddy_mangrove_roots"),
        "mangrove_roots" => return Some("mangrove_roots"),
        "moss_carpet" => return Some("moss_carpet"),
        "moss_block" => return Some("moss"),
        "mud" => return Some("mud"),
        "packed_mud" => return Some("packed_mud"),
        "nether_gold_ore" => return Some("nether_gold_ore"),
        "nether_quartz_ore" => return Some("nether_ore"),
        "nether_wart" => return Some("nether_wart"),
        "nether_sprouts" => return Some("nether_sprouts"),
        "netherite_block" => return Some("netherite_block"),
        "netherrack" => return Some("netherrack"),
        "crimson_nylium" | "warped_nylium" => return Some("nylium"),
        "nether_wart_block" | "warped_wart_block" => return Some("wart_block"),
        "pink_petals" => return Some("pink_petals"),
        "powder_snow" => return Some("powder_snow"),
        "rooted_dirt" => return Some("rooted_dirt"),
        "scaffolding" => return Some("scaffolding"),
        "sculk_catalyst" => return Some("sculk_catalyst"),
        "sculk_sensor" | "calibrated_sculk_sensor" => return Some("sculk_sensor"),
        "sculk_shrieker" => return Some("sculk_shrieker"),
        "sculk_vein" => return Some("sculk_vein"),
        "sculk" => return Some("sculk"),
        "shelf" => return Some("shelf"),
        "shroomlight" => return Some("shroomlight"),
        "slime_block" => return Some("slime_block"),
        "big_dripleaf" | "big_dripleaf_stem" => return Some("big_dripleaf"),
        "small_dripleaf" => return Some("small_dripleaf"),
        "snow" | "snow_block" => return Some("snow"),
        "soul_sand" => return Some("soul_sand"),
        "soul_soil" => return Some("soul_soil"),
        "sponge" => return Some("sponge"),
        "wet_sponge" => return Some("wet_sponge"),
        "spore_blossom" => return Some("spore_blossom"),
        "suspicious_gravel" => return Some("suspicious_gravel"),
        "suspicious_sand" => return Some("suspicious_sand"),
        "sweet_berry_bush" => return Some("sweet_berry_bush"),
        "spawner" => return Some("spawner"),
        "trial_spawner" => return Some("trial_spawner"),
        "vault" => return Some("vault"),
        "vine" | "twisting_vines" | "twisting_vines_plant" => return Some("vine"),
        "weeping_vines" | "weeping_vines_plant" => return Some("weeping_vines"),
        "seagrass" | "tall_seagrass" | "kelp" | "kelp_plant" => return Some("wet_grass"),
        "gravel" => return Some("gravel"),
        "sand" | "red_sand" => return Some("sand"),
        "grass_block" | "dirt" | "coarse_dirt" | "dirt_path" | "farmland" | "podzol"
        | "mycelium" => return Some("grass"),
        "ice" | "frosted_ice" | "packed_ice" | "blue_ice" | "glowstone" | "sea_lantern"
        | "redstone_lamp" => return Some("glass"),
        "iron_bars" => return Some("iron"),
        "iron_block"
        | "gold_block"
        | "iron_door"
        | "iron_trapdoor"
        | "heavy_weighted_pressure_plate" => return Some("metal"),
        "cactus" => return Some("wool"),
        "pumpkin" | "carved_pumpkin" | "jack_o_lantern" | "melon" => return Some("wood"),
        "chest" | "trapped_chest" | "ender_chest" | "barrel" | "bookshelf" | "crafting_table"
        | "jukebox" | "note_block" | "composter" | "loom" | "cartography_table"
        | "fletching_table" | "smithing_table" | "beehive" => return Some("wood"),
        _ => {}
    }
    if name.contains("copper_bulb") {
        return Some("copper_bulb");
    }
    if name.contains("copper_golem_statue") {
        return Some("copper_golem_statue");
    }
    if name.contains("copper_grate") {
        return Some("copper_grate");
    }
    if name.contains("copper") {
        return Some("copper");
    }
    if name.ends_with("_coral_block") {
        return Some("coral_block");
    }
    if name.ends_with("_froglight") {
        return Some("froglight");
    }
    if name.contains("mud_brick") {
        return Some("mud_bricks");
    }
    if name.contains("nether_brick") {
        return Some("nether_bricks");
    }
    if name.contains("resin_brick") {
        return Some("resin_bricks");
    }
    if name.starts_with("resin") {
        return Some("resin");
    }
    if name.contains("deepslate_brick") {
        return Some("deepslate_bricks");
    }
    if name.contains("deepslate_tile") {
        return Some("deepslate_tiles");
    }
    if name.contains("polished_deepslate") {
        return Some("polished_deepslate");
    }
    if name.contains("deepslate") {
        return Some("deepslate");
    }
    if name.contains("tuff_brick") {
        return Some("tuff_bricks");
    }
    if name.starts_with("polished_tuff") {
        return Some("polished_tuff");
    }
    if name.starts_with("tuff") {
        return Some("tuff");
    }
    if name.contains("glass") {
        return Some("glass");
    }
    if name.contains("sandstone") {
        return Some("sand");
    }
    if name.ends_with("_leaves") {
        return Some("grass");
    }
    if name.ends_with("_wool") || name.ends_with("_carpet") {
        return Some("wool");
    }
    if name.ends_with("_candle") || name == "candle" {
        return Some("candle");
    }
    if name.ends_with("_bed") {
        return Some("wood");
    }
    let unstripped = name.strip_prefix("stripped_").unwrap_or(name);
    if unstripped.starts_with("crimson_stem")
        || unstripped.starts_with("warped_stem")
        || unstripped.ends_with("_hyphae")
    {
        return Some("stem");
    }
    if unstripped.starts_with("crimson_") || unstripped.starts_with("warped_") {
        return Some("nether_wood");
    }
    if unstripped.starts_with("bamboo_") {
        return Some("bamboo_wood");
    }
    if unstripped.starts_with("cherry_") {
        return Some("cherry_wood");
    }
    if unstripped.ends_with("_hanging_sign") {
        return Some("hanging_sign");
    }
    if unstripped.ends_with("_sapling") {
        return Some("grass");
    }
    if [
        "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "pale_oak",
    ]
    .iter()
    .any(|wood| unstripped.starts_with(wood))
    {
        return Some("wood");
    }
    if matches!(
        name,
        "tall_grass"
            | "short_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "wither_rose"
            | "sunflower"
            | "lilac"
            | "rose_bush"
            | "peony"
            | "lily_pad"
            | "hay_block"
            | "sugar_cane"
            | "glow_lichen"
    ) || name.ends_with("_flower")
    {
        return Some("grass");
    }
    Some("stone")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn maps_protocol_sound_sources() {
        assert_eq!(category(0), Category::Master);
        assert_eq!(category(1), Category::Music);
        assert_eq!(category(2), Category::Record);
        assert_eq!(category(3), Category::Weather);
        assert_eq!(category(4), Category::Block);
        assert_eq!(category(5), Category::Hostile);
        assert_eq!(category(6), Category::Neutral);
        assert_eq!(category(7), Category::Player);
        assert_eq!(category(8), Category::Ambient);
        assert_eq!(category(9), Category::Master);
        assert_eq!(category(10), Category::Master);
        assert_eq!(category(-1), Category::Master);
        assert_eq!(category(11), Category::Master);
        assert_eq!(category(i32::MAX), Category::Master);
    }

    #[test]
    fn the_pickup_pitch_centres_on_two() {
        assert_eq!(pickup_pitch(0.5, 0.5), 2.0);
        assert!(pickup_pitch(0.0, 1.0) > 0.59 && pickup_pitch(1.0, 0.0) < 3.41);
    }

    #[test]
    fn validates_resource_locations() {
        for ok in [
            "block.stone.break",
            "minecraft:entity.zombie.hurt",
            "custom:some.pack/sound.v2",
            "a:b/c",
        ] {
            assert!(valid_resource_location(ok), "{ok}");
        }
        for bad in [
            "",
            "Block.Stone.Break",
            "minecraft:Upper",
            ":nopathnamespace",
            "ns:",
            "two:colons:here",
            "space in name",
            "snowman:\u{2603}",
        ] {
            assert!(!valid_resource_location(bad), "{bad}");
        }
    }

    #[test]
    fn classifies_common_blocks() {
        let cases: [(&str, Option<&str>); 32] = [
            ("stone", Some("stone")),
            ("coal_ore", Some("stone")),
            ("oak_log", Some("wood")),
            ("stripped_dark_oak_log", Some("wood")),
            ("oak_stairs", Some("wood")),
            ("birch_fence_gate", Some("wood")),
            ("oak_hanging_sign", Some("hanging_sign")),
            ("warped_roots", Some("roots")),
            ("stripped_crimson_stem", Some("stem")),
            ("warped_hyphae", Some("stem")),
            ("crimson_planks", Some("nether_wood")),
            ("bamboo_planks", Some("bamboo_wood")),
            ("cherry_log", Some("cherry_wood")),
            ("grass_block", Some("grass")),
            ("dirt", Some("grass")),
            ("oak_leaves", Some("grass")),
            ("red_sandstone", Some("sand")),
            ("deepslate_iron_ore", Some("deepslate")),
            ("chiseled_deepslate", Some("deepslate")),
            ("deepslate_brick_stairs", Some("deepslate_bricks")),
            ("white_wool", Some("wool")),
            ("green_carpet", Some("wool")),
            ("glass_pane", Some("glass")),
            ("blue_ice", Some("glass")),
            ("polished_tuff_wall", Some("polished_tuff")),
            ("waxed_exposed_copper_bulb", Some("copper_bulb")),
            ("waxed_copper_door", Some("copper")),
            ("red_nether_bricks", Some("nether_bricks")),
            ("mud_brick_slab", Some("mud_bricks")),
            ("turtle_egg", Some("stone")),
            ("water", None),
            ("cave_air", None),
        ];
        for (name, want) in cases {
            assert_eq!(sound_group(name), want, "{name}");
        }
    }

    #[test]
    fn builds_break_events_from_block_states() {
        let registry = BlockRegistry::from_blocks_report(
            br#"{
            "minecraft:stone": {"states": [{"id": 1, "default": true}]},
            "minecraft:oak_log": {"states": [{"id": 7, "default": true}]},
            "minecraft:water": {"states": [{"id": 8, "default": true}]}
        }"#,
        )
        .unwrap();
        assert_eq!(
            break_event(&registry, 1),
            Some("block.stone.break".to_string())
        );
        assert_eq!(
            break_event(&registry, 7),
            Some("block.wood.break".to_string())
        );
        assert_eq!(break_event(&registry, 8), None);
        assert_eq!(break_event(&registry, 9999), None);
    }
}
