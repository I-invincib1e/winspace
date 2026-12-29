//! Skin v1 is data only. Convert an entire document before publishing a Skin.
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Preset {
    #[default]
    Obsidian,
    Monochrome,
}

impl Preset {
    pub const ALL: [Self; 2] = [Self::Obsidian, Self::Monochrome];

    pub fn folder(self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidian",
            Self::Monochrome => "Monochrome",
        }
    }

    pub fn source(self) -> &'static str {
        match self {
            Self::Obsidian => include_str!("../skins/Obsidian/skin.toml"),
            Self::Monochrome => include_str!("../skins/Monochrome/skin.toml"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GlassMode {
    #[default]
    Adaptive,
    Glass,
    Opaque,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialSettings {
    pub opacity: f32,
    pub tint_strength: f32,
    pub edge_highlight: f32,
    pub reflection_strength: f32,
    pub glass_mode: GlassMode,
    pub shadow_strength: f32,
}

impl Default for MaterialSettings {
    fn default() -> Self {
        Self {
            opacity: 0.94,
            tint_strength: 0.78,
            edge_highlight: 0.85,
            reflection_strength: 0.65,
            glass_mode: GlassMode::Adaptive,
            shadow_strength: 0.75,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionSettings {
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
    pub settle_threshold: f32,
    pub reduced_motion: Option<bool>,
}

impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            stiffness: 320.0,
            damping: 28.0,
            mass: 1.0,
            settle_threshold: 0.25,
            reduced_motion: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeometrySettings {
    pub minimum_width: i32,
    pub maximum_width: i32,
    pub padding: i32,
    pub corner_curvature: f32,
    pub bubble_spacing: i32,
    pub surface_tension: f32,
}

impl Default for GeometrySettings {
    fn default() -> Self {
        Self {
            minimum_width: 92,
            maximum_width: 420,
            padding: 14,
            corner_curvature: 0.88,
            bubble_spacing: 10,
            surface_tension: 0.65,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractionSettings {
    pub hover_delay: u64,
    pub collapse_delay: u64,
    pub proximity_response: f32,
    pub split_activities: bool,
}

impl Default for InteractionSettings {
    fn default() -> Self {
        Self {
            hover_delay: 250,
            collapse_delay: 400,
            proximity_response: 0.75,
            split_activities: true,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: i64,
    name: String,
    palette: Palette,
    layout: Layout,
    motion: Motion,
    #[serde(default)]
    material: Option<MaterialDoc>,
    #[serde(default)]
    geometry: Option<GeometryDoc>,
    #[serde(default)]
    interaction: Option<InteractionDoc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    background: String,
    foreground: String,
    accent: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    radius: i64,
    offset_x: i64,
    show_artwork: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Motion {
    duration_ms: i64,
    #[serde(default)]
    stiffness: Option<f64>,
    #[serde(default)]
    damping: Option<f64>,
    #[serde(default)]
    mass: Option<f64>,
    #[serde(default)]
    settle_threshold: Option<f64>,
    #[serde(default)]
    reduced_motion: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialDoc {
    #[serde(default)]
    opacity: Option<f64>,
    #[serde(default)]
    tint_strength: Option<f64>,
    #[serde(default)]
    edge_highlight: Option<f64>,
    #[serde(default)]
    reflection_strength: Option<f64>,
    #[serde(default)]
    glass_mode: Option<String>,
    #[serde(default)]
    shadow_strength: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GeometryDoc {
    #[serde(default)]
    minimum_width: Option<i64>,
    #[serde(default)]
    maximum_width: Option<i64>,
    #[serde(default)]
    padding: Option<i64>,
    #[serde(default)]
    corner_curvature: Option<f64>,
    #[serde(default)]
    bubble_spacing: Option<i64>,
    #[serde(default)]
    surface_tension: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InteractionDoc {
    #[serde(default)]
    hover_delay: Option<i64>,
    #[serde(default)]
    collapse_delay: Option<i64>,
    #[serde(default)]
    proximity_response: Option<f64>,
    #[serde(default)]
    split_activities: Option<bool>,
}

// RGB stored with red in the least significant byte, like a Windows COLORREF.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Color(pub u32);

impl Color {
    fn parse(key: &str, value: &str) -> Result<Self, String> {
        if let Some(hex) = value.strip_prefix('#')
            && hex.len() == 6
            && hex.bytes().all(|c| c.is_ascii_hexdigit())
            && let Ok(rgb) = u32::from_str_radix(hex, 16)
        {
            return Ok(Self(rgb.swap_bytes() >> 8));
        }
        Err(format!("palette.{key} must use #RRGGBB"))
    }

    fn luminance(self) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((self.0 >> shift) & 255) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
    }

    pub(crate) fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    pub fn mix(self, other: Self, percent: u32) -> Self {
        let component = |shift: u32| {
            let a = (self.0 >> shift) & 255;
            let b = (other.0 >> shift) & 255;
            ((a * (100 - percent) + b * percent) / 100) << shift
        };
        Self(component(0) | component(8) | component(16))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub name: String,
    pub background: Color,
    pub foreground: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub highlight: Color,
    pub muted: Color,
    pub surface: Color,
    pub radius: i32,
    pub offset_x: i32,
    pub show_artwork: bool,
    pub duration: Duration,
    pub material: MaterialSettings,
    pub motion_physics: MotionSettings,
    pub geometry: GeometrySettings,
    pub interaction: InteractionSettings,
}

impl Eq for Skin {}

fn checked_range(
    key: &str,
    value: Option<f64>,
    min: f64,
    max: f64,
    default: f32,
) -> Result<f32, String> {
    match value {
        Some(v) if v.is_finite() && (min..=max).contains(&v) => Ok(v as f32),
        Some(_) => Err(format!("{key} must be {min}–{max}")),
        None => Ok(default),
    }
}

fn checked_int(
    key: &str,
    value: Option<i64>,
    min: i64,
    max: i64,
    default: i32,
) -> Result<i32, String> {
    match value {
        Some(v) if (min..=max).contains(&v) => Ok(v as i32),
        Some(_) => Err(format!("{key} must be {min}–{max}")),
        None => Ok(default),
    }
}

impl Default for Skin {
    fn default() -> Self {
        Self::parse(Preset::Obsidian.source()).expect("bundled Obsidian is validated by tests")
    }
}

impl Skin {
    pub fn parse(text: &str) -> Result<Self, String> {
        let doc: Document = toml::from_str(text).map_err(|error| {
            let offset = error.span().map_or(0, |s| s.start.min(text.len()));
            let line = text.as_bytes()[..offset]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1;
            format!(
                "Line {line} — {}",
                error.message().lines().next().unwrap_or("invalid TOML")
            )
        })?;
        if doc.schema_version != 1 {
            return Err("schema_version must be 1".into());
        }
        let name = doc.name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err("name must contain 1–64 printable characters".into());
        }
        if !(0..=32).contains(&doc.layout.radius) {
            return Err("layout.radius must be 0–32".into());
        }
        if !(0..=400).contains(&doc.motion.duration_ms) {
            return Err("motion.duration_ms must be 0–400".into());
        }

        let background = Color::parse("background", &doc.palette.background)?;
        let foreground = Color::parse("foreground", &doc.palette.foreground)?;
        let accent = Color::parse("accent", &doc.palette.accent)?;
        if foreground.contrast(background) < 4.5 {
            return Err("palette.foreground needs 4.5:1 contrast against background".into());
        }
        // Protect secondary text and button labels even on custom light skins.
        let readable = |color: Color, against: Color, fallback: Color| {
            if color.contrast(against) >= 4.5 {
                color
            } else {
                fallback
            }
        };
        let highlight = readable(accent, background, foreground);
        let on_accent = readable(
            background,
            accent,
            readable(Color(0), accent, Color(0xffffff)),
        );
        let surface = readable(background.mix(foreground, 12), foreground, background);
        let muted = readable(background.mix(foreground, 75), background, foreground);

        let mut material = MaterialSettings::default();
        if (accent == foreground
            && matches!((background.0, foreground.0), (0, 0xffffff) | (0xffffff, 0)))
            || foreground.contrast(background) < 7.0
        {
            material.glass_mode = GlassMode::Opaque;
            material.opacity = 1.0;
        }
        if let Some(m) = doc.material {
            material.opacity =
                checked_range("material.opacity", m.opacity, 0.55, 1.0, material.opacity)?;
            material.tint_strength = checked_range(
                "material.tint_strength",
                m.tint_strength,
                0.0,
                1.0,
                material.tint_strength,
            )?;
            material.edge_highlight = checked_range(
                "material.edge_highlight",
                m.edge_highlight,
                0.0,
                1.0,
                material.edge_highlight,
            )?;
            material.reflection_strength = checked_range(
                "material.reflection_strength",
                m.reflection_strength,
                0.0,
                1.0,
                material.reflection_strength,
            )?;
            material.shadow_strength = checked_range(
                "material.shadow_strength",
                m.shadow_strength,
                0.0,
                1.0,
                material.shadow_strength,
            )?;
            if let Some(mode) = m.glass_mode {
                material.glass_mode = match mode.trim().to_ascii_lowercase().as_str() {
                    "adaptive" => GlassMode::Adaptive,
                    "glass" => GlassMode::Glass,
                    "opaque" => GlassMode::Opaque,
                    _ => return Err("material.glass_mode must be adaptive, glass or opaque".into()),
                };
            }
        }

        let motion_physics = MotionSettings {
            stiffness: checked_range(
                "motion.stiffness",
                doc.motion.stiffness,
                40.0,
                1200.0,
                320.0,
            )?,
            damping: checked_range("motion.damping", doc.motion.damping, 4.0, 120.0, 28.0)?,
            mass: checked_range("motion.mass", doc.motion.mass, 0.2, 5.0, 1.0)?,
            settle_threshold: checked_range(
                "motion.settle_threshold",
                doc.motion.settle_threshold,
                0.01,
                2.0,
                0.25,
            )?,
            reduced_motion: doc.motion.reduced_motion,
        };

        let mut geometry = GeometrySettings::default();
        if let Some(g) = doc.geometry {
            geometry.minimum_width = checked_int(
                "geometry.minimum_width",
                g.minimum_width,
                64,
                320,
                geometry.minimum_width,
            )?;
            geometry.maximum_width = checked_int(
                "geometry.maximum_width",
                g.maximum_width,
                240,
                640,
                geometry.maximum_width,
            )?;
            if geometry.minimum_width > geometry.maximum_width {
                return Err("geometry.minimum_width must not exceed geometry.maximum_width".into());
            }
            geometry.padding = checked_int("geometry.padding", g.padding, 6, 32, geometry.padding)?;
            geometry.corner_curvature = checked_range(
                "geometry.corner_curvature",
                g.corner_curvature,
                0.0,
                1.0,
                geometry.corner_curvature,
            )?;
            geometry.bubble_spacing = checked_int(
                "geometry.bubble_spacing",
                g.bubble_spacing,
                4,
                36,
                geometry.bubble_spacing,
            )?;
            geometry.surface_tension = checked_range(
                "geometry.surface_tension",
                g.surface_tension,
                0.0,
                1.0,
                geometry.surface_tension,
            )?;
        }

        let mut interaction = InteractionSettings::default();
        if let Some(i) = doc.interaction {
            interaction.hover_delay = checked_int(
                "interaction.hover_delay",
                i.hover_delay,
                0,
                1500,
                interaction.hover_delay as i32,
            )? as u64;
            interaction.collapse_delay = checked_int(
                "interaction.collapse_delay",
                i.collapse_delay,
                0,
                2000,
                interaction.collapse_delay as i32,
            )? as u64;
            interaction.proximity_response = checked_range(
                "interaction.proximity_response",
                i.proximity_response,
                0.0,
                1.0,
                interaction.proximity_response,
            )?;
            if let Some(split) = i.split_activities {
                interaction.split_activities = split;
            }
        }

        Ok(Self {
            name: name.into(),
            background,
            foreground,
            accent,
            on_accent,
            highlight,
            muted,
            surface,
            radius: doc.layout.radius as i32,
            offset_x: doc.layout.offset_x.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            show_artwork: doc.layout.show_artwork,
            duration: Duration::from_millis(doc.motion.duration_ms as u64),
            material,
            motion_physics,
            geometry,
            interaction,
        })
    }

    // Preserve a black/white high-contrast palette and protect custom text
    // pairs that lack the extra contrast needed for a translucent backdrop.
    #[cfg(windows)]
    pub fn solid_surface(&self) -> bool {
        (self.accent == self.foreground
            && matches!(
                (self.background.0, self.foreground.0),
                (0, 0xffffff) | (0xffffff, 0)
            ))
            || self.foreground.contrast(self.background) < 7.
    }

    pub fn motion(&self, reduced: bool) -> Duration {
        if reduced || self.motion_physics.reduced_motion == Some(true) {
            Duration::ZERO
        } else {
            self.duration
        }
    }

    pub fn hover_delay(&self) -> Duration {
        Duration::from_millis(self.interaction.hover_delay)
    }

    pub fn collapse_delay(&self) -> Duration {
        Duration::from_millis(self.interaction.collapse_delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_settings_and_motion_boundaries() {
        for item in Preset::ALL {
            let parsed = Skin::parse(item.source()).unwrap();
            assert_eq!(parsed.name, item.folder());
            assert_eq!(parsed.motion(true), Duration::ZERO);
        }
        let obsidian = Skin::default();
        assert_eq!(obsidian.background, Color(0x0c0a09));
        assert!(obsidian.show_artwork);
        let mono = Skin::parse(Preset::Monochrome.source()).unwrap();
        assert!(!mono.show_artwork);
        assert_eq!(mono.foreground.contrast(mono.background), 21.0);
        for (radius, ms) in [(0, 0), (32, 400)] {
            let parsed = Skin::parse(
                &Preset::Obsidian
                    .source()
                    .replace("radius = 18", &format!("radius = {radius}"))
                    .replace("180", &ms.to_string()),
            )
            .unwrap();
            assert_eq!(parsed.motion(false), Duration::from_millis(ms));
            assert_eq!(parsed.radius, radius);
        }
    }

    #[test]
    fn invalid_values_report_a_key_or_line() {
        for (old, new, error) in [
            ("version = 1", "version = 2", "schema_version"),
            ("radius = 18", "radius = -1", "layout.radius"),
            ("radius = 18", "radius = 33", "layout.radius"),
            ("180", "401", "motion.duration_ms"),
            ("180", "-1", "motion.duration_ms"),
            ("#090A0C", "090A0C", "palette.background"),
            ("#9BE5C9", "#abcdex", "palette.accent"),
            ("#F6F7FA", "#FFF", "palette.foreground"),
            ("#F6F7FA", "#111111", "4.5:1"),
            ("Obsidian", "  ", "name"),
            ("offset_x = 0", "", "offset_x"),
            ("true", "1", "Line"),
            ("[layout]", "[layout]\nscript = 'bad'", "script"),
            ("name =", "misspelled =", "misspelled"),
            ("[palette]", "[palette", "Line"),
        ] {
            let message = Skin::parse(&Preset::Obsidian.source().replace(old, new)).unwrap_err();
            assert!(message.contains(error), "{message} should identify {error}");
        }
    }

    #[test]
    fn contrast_is_checked_before_rounding_and_accents_stay_legible() {
        let light = Preset::Obsidian
            .source()
            .replace("#090A0C", "#FFFFFF")
            .replace("#F6F7FA", "#767676")
            .replace("#9BE5C9", "#FEFEFE");
        let skin = Skin::parse(&light).unwrap();
        assert!(skin.highlight.contrast(skin.background) >= 4.5);
        assert!(skin.on_accent.contrast(skin.accent) >= 4.5);
        assert!(Skin::parse(&light.replace("#767676", "#777777")).is_err());
    }

    #[test]
    fn liquid_toml_sections_parse_validate_and_default_cleanly() {
        let base = Skin::parse(Preset::Obsidian.source()).unwrap();
        assert_eq!(base.material, MaterialSettings::default());
        assert_eq!(base.motion_physics, MotionSettings::default());
        assert_eq!(base.geometry, GeometrySettings::default());
        assert_eq!(base.interaction, InteractionSettings::default());

        let extended = format!(
            "{}\n\
            stiffness = 480.0\n\
            damping = 34.0\n\
            mass = 1.2\n\
            settle_threshold = 0.15\n\
            reduced_motion = true\n\
            [material]\n\
            opacity = 0.88\n\
            tint_strength = 0.65\n\
            edge_highlight = 0.90\n\
            reflection_strength = 0.50\n\
            glass_mode = 'glass'\n\
            shadow_strength = 0.60\n\
            [geometry]\n\
            minimum_width = 88\n\
            maximum_width = 460\n\
            padding = 16\n\
            corner_curvature = 0.95\n\
            bubble_spacing = 12\n\
            surface_tension = 0.72\n\
            [interaction]\n\
            hover_delay = 180\n\
            collapse_delay = 320\n\
            proximity_response = 0.85\n\
            split_activities = false\n",
            Preset::Obsidian.source()
        );
        let parsed = Skin::parse(&extended).unwrap();
        assert_eq!(parsed.material.glass_mode, GlassMode::Glass);
        assert!((parsed.material.opacity - 0.88).abs() < 1e-6);
        assert!((parsed.motion_physics.stiffness - 480.0).abs() < 1e-6);
        assert_eq!(parsed.motion(false), Duration::ZERO);
        assert_eq!(parsed.geometry.minimum_width, 88);
        assert_eq!(parsed.geometry.maximum_width, 460);
        assert_eq!(parsed.geometry.bubble_spacing, 12);
        assert_eq!(parsed.interaction.hover_delay, 180);
        assert!(!parsed.interaction.split_activities);

        for bad in [
            "[material]\nopacity = 0.4",
            "[material]\nglass_mode = 'frosted'",
            "[geometry]\nminimum_width = 300\nmaximum_width = 250",
            "[interaction]\nhover_delay = 5000",
        ] {
            let doc = format!("{}\n{bad}", Preset::Obsidian.source());
            assert!(Skin::parse(&doc).is_err(), "expected error for:\n{bad}");
        }
    }
}
