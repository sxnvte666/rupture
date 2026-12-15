use serde_json::{Map, Number, Value};

use crate::config::parse_color;
use crate::theme::ThemeError;

pub const MAX_RADIUS: f32 = 24.0;
pub const MAX_BLUR: f32 = 32.0;
pub const MAX_PARTICLE_DENSITY: u16 = 200;
pub const MIN_PARTICLE_SPEED: f32 = 0.1;
pub const MAX_PARTICLE_SPEED: f32 = 3.0;
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_FONT_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_SOUND_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_ASSET_NAME_CHARS: usize = 64;
pub const MAX_ASSETS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    Image,
    Logo,
    Art,
    Video,
    Font,
    Sound,
}

impl AssetKind {
    pub const fn max_bytes(self) -> u64 {
        match self {
            Self::Image | Self::Logo | Self::Art => MAX_IMAGE_BYTES,
            Self::Video => MAX_VIDEO_BYTES,
            Self::Font => MAX_FONT_BYTES,
            Self::Sound => MAX_SOUND_BYTES,
        }
    }

    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Image => &["png", "jpg", "jpeg", "webp"],
            Self::Logo => &["png"],
            Self::Art => &["png", "webp"],
            Self::Video => &["mp4", "webm"],
            Self::Font => &["ttf", "otf"],
            Self::Sound => &["ogg", "wav"],
        }
    }
}

pub fn asset_name_valid(name: &str, kind: AssetKind) -> bool {
    let name_ok = !name.is_empty()
        && name.len() <= MAX_ASSET_NAME_CHARS
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    name_ok
        && name.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && kind
                    .extensions()
                    .iter()
                    .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LauncherPalette {
    pub bg: Option<u32>,
    pub surface: Option<u32>,
    pub surface_hover: Option<u32>,
    pub text: Option<u32>,
    pub text_dim: Option<u32>,
    pub accent: Option<u32>,
    pub accent_hover: Option<u32>,
    pub accent_bright: Option<u32>,
    pub danger: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherGradient {
    pub from: u32,
    pub to: u32,
    pub angle_deg: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundKind {
    Scene,
    Image,
    Video,
    Color,
}

impl BackgroundKind {
    const fn key(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Image => "image",
            Self::Video => "video",
            Self::Color => "color",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [Self::Scene, Self::Image, Self::Video, Self::Color]
            .into_iter()
            .find(|kind| kind.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherBackground {
    pub kind: BackgroundKind,
    pub file: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundFit {
    Cover,
    Contain,
}

impl BackgroundFit {
    const fn key(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtSide {
    Left,
    Right,
}

/// A foreground picture (for example a character) drawn over the background.
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherArt {
    pub file: String,
    pub side: ArtSide,
    pub scale: f32,
    pub opacity: f32,
}

pub const MIN_ART_SCALE: f32 = 0.2;
pub const MAX_ART_SCALE: f32 = 1.5;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherSounds {
    pub click: Option<String>,
    pub hover: Option<String>,
    pub launch: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    None,
    Petals,
    Snow,
    Stars,
    Lilies,
    Bubbles,
}

impl ParticleKind {
    const ALL: [Self; 6] = [
        Self::None,
        Self::Petals,
        Self::Snow,
        Self::Stars,
        Self::Lilies,
        Self::Bubbles,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Petals => "petals",
            Self::Snow => "snow",
            Self::Stars => "stars",
            Self::Lilies => "lilies",
            Self::Bubbles => "bubbles",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherParticles {
    pub kind: ParticleKind,
    pub density: Option<u16>,
    pub color: Option<u32>,
    pub speed: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherTheme {
    pub palette: LauncherPalette,
    pub gradient: Option<LauncherGradient>,
    pub corner_radius: Option<f32>,
    pub panel_opacity: Option<f32>,
    pub blur: Option<f32>,
    pub background: Option<LauncherBackground>,
    pub fit: Option<BackgroundFit>,
    pub dim: Option<f32>,
    pub logo: Option<String>,
    pub art: Option<LauncherArt>,
    pub font: Option<String>,
    pub sounds: LauncherSounds,
    pub particles: Option<LauncherParticles>,
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn object<'a>(value: &'a Value, what: &'static str) -> Result<&'a Map<String, Value>, ThemeError> {
    value.as_object().ok_or(ThemeError::Invalid(what))
}

fn rgb(value: &Value, what: &'static str) -> Result<u32, ThemeError> {
    value
        .as_str()
        .filter(|text| text.len() == 7)
        .and_then(parse_color)
        .map(|rgba| rgba >> 8)
        .ok_or(ThemeError::Invalid(what))
}

fn opt_rgb(
    object: &Map<String, Value>,
    key: &str,
    what: &'static str,
) -> Result<Option<u32>, ThemeError> {
    field(object, key).map(|value| rgb(value, what)).transpose()
}

fn ranged(value: &Value, min: f32, max: f32, what: &'static str) -> Result<f32, ThemeError> {
    value
        .as_f64()
        .map(|number| number as f32)
        .filter(|number| (min..=max).contains(number))
        .ok_or(ThemeError::Invalid(what))
}

fn opt_ranged(
    object: &Map<String, Value>,
    key: &str,
    min: f32,
    max: f32,
    what: &'static str,
) -> Result<Option<f32>, ThemeError> {
    field(object, key)
        .map(|value| ranged(value, min, max, what))
        .transpose()
}

fn opt_asset(
    object: &Map<String, Value>,
    key: &str,
    kind: AssetKind,
    what: &'static str,
) -> Result<Option<String>, ThemeError> {
    field(object, key)
        .map(|value| {
            value
                .as_str()
                .filter(|name| asset_name_valid(name, kind))
                .map(str::to_string)
                .ok_or(ThemeError::Invalid(what))
        })
        .transpose()
}

fn number(value: f32) -> Value {
    Number::from_f64(f64::from(value)).map_or(Value::Null, Value::Number)
}

fn hex(rgb: u32) -> Value {
    Value::from(format!("#{:06x}", rgb & 0xff_ffff))
}

impl LauncherTheme {
    pub fn asset_refs(&self) -> Vec<(AssetKind, &str)> {
        let mut refs = Vec::new();
        if let Some(background) = &self.background
            && let Some(file) = &background.file
        {
            let kind = match background.kind {
                BackgroundKind::Video => AssetKind::Video,
                _ => AssetKind::Image,
            };
            refs.push((kind, file.as_str()));
        }
        let singles = [
            (AssetKind::Logo, &self.logo),
            (AssetKind::Font, &self.font),
            (AssetKind::Sound, &self.sounds.click),
            (AssetKind::Sound, &self.sounds.hover),
            (AssetKind::Sound, &self.sounds.launch),
        ];
        if let Some(art) = &self.art {
            refs.push((AssetKind::Art, art.file.as_str()));
        }
        refs.extend(
            singles
                .into_iter()
                .filter_map(|(kind, name)| name.as_deref().map(|name| (kind, name))),
        );
        refs
    }

    pub fn has_assets(&self) -> bool {
        !self.asset_refs().is_empty()
    }

    pub(crate) fn from_value(value: &Value) -> Result<Self, ThemeError> {
        let root = object(value, "launcher")?;
        let mut theme = Self::default();
        if let Some(value) = field(root, "palette") {
            let palette = object(value, "launcher palette")?;
            theme.palette = LauncherPalette {
                bg: opt_rgb(palette, "bg", "launcher palette bg")?,
                surface: opt_rgb(palette, "surface", "launcher palette surface")?,
                surface_hover: opt_rgb(palette, "surface_hover", "launcher palette surface_hover")?,
                text: opt_rgb(palette, "text", "launcher palette text")?,
                text_dim: opt_rgb(palette, "text_dim", "launcher palette text_dim")?,
                accent: opt_rgb(palette, "accent", "launcher palette accent")?,
                accent_hover: opt_rgb(palette, "accent_hover", "launcher palette accent_hover")?,
                accent_bright: opt_rgb(palette, "accent_bright", "launcher palette accent_bright")?,
                danger: opt_rgb(palette, "danger", "launcher palette danger")?,
            };
        }
        if let Some(value) = field(root, "gradient") {
            let gradient = object(value, "launcher gradient")?;
            let from = field(gradient, "from").ok_or(ThemeError::Invalid("launcher gradient"))?;
            let to = field(gradient, "to").ok_or(ThemeError::Invalid("launcher gradient"))?;
            theme.gradient = Some(LauncherGradient {
                from: rgb(from, "launcher gradient")?,
                to: rgb(to, "launcher gradient")?,
                angle_deg: opt_ranged(gradient, "angle_deg", 0.0, 360.0, "launcher gradient")?
                    .unwrap_or(0.0),
            });
        }
        theme.corner_radius = opt_ranged(
            root,
            "corner_radius",
            0.0,
            MAX_RADIUS,
            "launcher corner_radius",
        )?;
        theme.panel_opacity =
            opt_ranged(root, "panel_opacity", 0.0, 1.0, "launcher panel_opacity")?;
        theme.blur = opt_ranged(root, "blur", 0.0, MAX_BLUR, "launcher blur")?;
        if let Some(value) = field(root, "background") {
            let background = object(value, "launcher background")?;
            let kind = background
                .get("kind")
                .and_then(Value::as_str)
                .and_then(BackgroundKind::from_key)
                .ok_or(ThemeError::Invalid("launcher background"))?;
            let asset_kind = match kind {
                BackgroundKind::Image => Some(AssetKind::Image),
                BackgroundKind::Video => Some(AssetKind::Video),
                BackgroundKind::Scene | BackgroundKind::Color => None,
            };
            let file = match asset_kind {
                Some(asset_kind) => Some(
                    opt_asset(background, "file", asset_kind, "launcher background")?
                        .ok_or(ThemeError::Invalid("launcher background"))?,
                ),
                None if field(background, "file").is_some() => {
                    return Err(ThemeError::Invalid("launcher background"));
                }
                None => None,
            };
            theme.background = Some(LauncherBackground { kind, file });
        }
        theme.fit = field(root, "fit")
            .map(|value| match value.as_str() {
                Some("cover") => Ok(BackgroundFit::Cover),
                Some("contain") => Ok(BackgroundFit::Contain),
                _ => Err(ThemeError::Invalid("launcher fit")),
            })
            .transpose()?;
        theme.dim = opt_ranged(root, "dim", 0.0, 1.0, "launcher dim")?;
        theme.logo = opt_asset(root, "logo", AssetKind::Logo, "launcher logo")?;
        if let Some(value) = field(root, "art") {
            let art = object(value, "launcher art")?;
            let file = opt_asset(art, "file", AssetKind::Art, "launcher art")?
                .ok_or(ThemeError::Invalid("launcher art"))?;
            let side = match field(art, "side").map(Value::as_str) {
                None | Some(Some("right")) => ArtSide::Right,
                Some(Some("left")) => ArtSide::Left,
                _ => return Err(ThemeError::Invalid("launcher art")),
            };
            theme.art = Some(LauncherArt {
                file,
                side,
                scale: opt_ranged(art, "scale", MIN_ART_SCALE, MAX_ART_SCALE, "launcher art")?
                    .unwrap_or(1.0),
                opacity: opt_ranged(art, "opacity", 0.0, 1.0, "launcher art")?.unwrap_or(1.0),
            });
        }
        theme.font = opt_asset(root, "font", AssetKind::Font, "launcher font")?;
        if let Some(value) = field(root, "sounds") {
            let sounds = object(value, "launcher sounds")?;
            theme.sounds = LauncherSounds {
                click: opt_asset(sounds, "click", AssetKind::Sound, "launcher sounds")?,
                hover: opt_asset(sounds, "hover", AssetKind::Sound, "launcher sounds")?,
                launch: opt_asset(sounds, "launch", AssetKind::Sound, "launcher sounds")?,
            };
        }
        if let Some(value) = field(root, "particles") {
            let particles = object(value, "launcher particles")?;
            let kind = particles
                .get("kind")
                .and_then(Value::as_str)
                .and_then(|key| ParticleKind::ALL.into_iter().find(|kind| kind.key() == key))
                .ok_or(ThemeError::Invalid("launcher particles"))?;
            let density = field(particles, "density")
                .map(|value| {
                    value
                        .as_u64()
                        .filter(|density| *density <= u64::from(MAX_PARTICLE_DENSITY))
                        .map(|density| density as u16)
                        .ok_or(ThemeError::Invalid("launcher particles"))
                })
                .transpose()?;
            theme.particles = Some(LauncherParticles {
                kind,
                density,
                color: opt_rgb(particles, "color", "launcher particles")?,
                speed: opt_ranged(
                    particles,
                    "speed",
                    MIN_PARTICLE_SPEED,
                    MAX_PARTICLE_SPEED,
                    "launcher particles",
                )?,
            });
        }
        if theme.asset_refs().len() > MAX_ASSETS {
            return Err(ThemeError::Invalid("launcher"));
        }
        Ok(theme)
    }

    pub(crate) fn to_value(&self) -> Value {
        let mut root = Map::new();
        let colors = [
            ("bg", self.palette.bg),
            ("surface", self.palette.surface),
            ("surface_hover", self.palette.surface_hover),
            ("text", self.palette.text),
            ("text_dim", self.palette.text_dim),
            ("accent", self.palette.accent),
            ("accent_hover", self.palette.accent_hover),
            ("accent_bright", self.palette.accent_bright),
            ("danger", self.palette.danger),
        ];
        let palette: Map<String, Value> = colors
            .into_iter()
            .filter_map(|(key, color)| color.map(|color| (key.to_string(), hex(color))))
            .collect();
        if !palette.is_empty() {
            root.insert("palette".into(), Value::Object(palette));
        }
        if let Some(gradient) = self.gradient {
            let mut map = Map::new();
            map.insert("from".into(), hex(gradient.from));
            map.insert("to".into(), hex(gradient.to));
            map.insert("angle_deg".into(), number(gradient.angle_deg));
            root.insert("gradient".into(), Value::Object(map));
        }
        let numbers = [
            ("corner_radius", self.corner_radius),
            ("panel_opacity", self.panel_opacity),
            ("blur", self.blur),
            ("dim", self.dim),
        ];
        for (key, value) in numbers {
            if let Some(value) = value {
                root.insert(key.into(), number(value));
            }
        }
        if let Some(background) = &self.background {
            let mut map = Map::new();
            map.insert("kind".into(), Value::from(background.kind.key()));
            if let Some(file) = &background.file {
                map.insert("file".into(), Value::from(file.as_str()));
            }
            root.insert("background".into(), Value::Object(map));
        }
        if let Some(fit) = self.fit {
            root.insert("fit".into(), Value::from(fit.key()));
        }
        if let Some(logo) = &self.logo {
            root.insert("logo".into(), Value::from(logo.as_str()));
        }
        if let Some(art) = &self.art {
            let mut map = Map::new();
            map.insert("file".into(), Value::from(art.file.as_str()));
            let side = if art.side == ArtSide::Left {
                "left"
            } else {
                "right"
            };
            map.insert("side".into(), Value::from(side));
            map.insert("scale".into(), number(art.scale));
            map.insert("opacity".into(), number(art.opacity));
            root.insert("art".into(), Value::Object(map));
        }
        if let Some(font) = &self.font {
            root.insert("font".into(), Value::from(font.as_str()));
        }
        let sounds: Map<String, Value> = [
            ("click", &self.sounds.click),
            ("hover", &self.sounds.hover),
            ("launch", &self.sounds.launch),
        ]
        .into_iter()
        .filter_map(|(key, name)| {
            name.as_deref()
                .map(|name| (key.to_string(), Value::from(name)))
        })
        .collect();
        if !sounds.is_empty() {
            root.insert("sounds".into(), Value::Object(sounds));
        }
        if let Some(particles) = self.particles {
            let mut map = Map::new();
            map.insert("kind".into(), Value::from(particles.kind.key()));
            if let Some(density) = particles.density {
                map.insert("density".into(), Value::from(density));
            }
            if let Some(color) = particles.color {
                map.insert("color".into(), hex(color));
            }
            if let Some(speed) = particles.speed {
                map.insert("speed".into(), number(speed));
            }
            root.insert("particles".into(), Value::Object(map));
        }
        Value::Object(root)
    }
}
