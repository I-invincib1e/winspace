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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: i64,
    name: String,
    palette: Palette,
    layout: Layout,
    motion: Motion,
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

#[derive(Debug, Clone, Eq, PartialEq)]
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
        if reduced {
            Duration::ZERO
        } else {
            self.duration
        }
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
}
