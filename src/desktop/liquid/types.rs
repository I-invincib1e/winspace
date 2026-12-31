#![allow(dead_code)]
//! Shared types and frozen contract for the `--liquid` presentation and interaction layer.
use crate::skin::{Color, GlassMode, Skin};
use inv_island::{Card, Transport};
use windows_sys::Win32::Foundation::{POINT, RECT};

use super::super::panel::{Action, Artwork, Font, Symbol};

/// Floating-point rectangle in Scene DIPs. Scene origin `(0.0, 0.0)` sits at
/// the primary island's horizontal center and top anchor (`8 DIP` below top edge).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px <= self.right() && py <= self.bottom()
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            w: self.w + (other.w - self.w) * t,
            h: self.h + (other.h - self.h) * t,
        }
    }

    pub fn to_px_rect(self, origin_x_dip: f32, origin_y_dip: f32, dpi: i32) -> RECT {
        let px = |dip: f32| (dip * dpi as f32 / 96.0).round() as i32;
        RECT {
            left: px(self.x - origin_x_dip),
            top: px(self.y - origin_y_dip),
            right: px(self.right() - origin_x_dip),
            bottom: px(self.bottom() - origin_y_dip),
        }
    }
}

#[inline]
pub fn dip_to_px(dip: f32, dpi: i32) -> f32 {
    dip * dpi as f32 / 96.0
}

#[inline]
pub fn px_to_dip(px: f32, dpi: i32) -> f32 {
    px * 96.0 / dpi.max(48) as f32
}

/// Persistent element identities preserved across Dormant, Compact, Split, and Expanded transitions.
/// No element ID may appear twice in one `LiquidScene` or frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementId {
    DormantMark,
    DormantTime,
    MediaArtwork,
    MediaTitle,
    MediaArtist,
    MediaWaveform,
    MediaPlayback,
    MediaPrevious,
    MediaNext,
    MediaProgress,
    MediaElapsed,
    MediaRemaining,
    FocusIndicator,
    FocusStatus,
    FocusRemaining,
    FocusActionPrimary,
    FocusActionSecondary,
    Divider,
    PrivacyDot(u8),
    PageDot(u8),
    DockButton(u8),
    ContextMenuTrigger,
    ContextHide,
    ControlMute,
    ControlVolume,
    ControlBrightnessIcon,
    ControlBrightness,
    ControlDevice(u8),
    ControlMixer,
    ControlBluetooth,
    ControlStats,
    ShelfDropZone,
    ShelfItem(u8),
    ShelfRemove(u8),
    ShelfClear,
    ShelfPaste,
    ShelfHint,
    NoteHeader,
    NoteStatus,
    NoteContent,
    NotePaste,
    NoteCopy,
    NoteClear,
    HudIcon,
    HudSlider,
    HudLabel,
    CompletionCheck,
    CompletionLabel,
    #[cfg(feature = "assistant")]
    AssistantHeader,
    #[cfg(feature = "assistant")]
    AssistantStatus,
    #[cfg(feature = "assistant")]
    AssistantPrompt,
    #[cfg(feature = "assistant")]
    AssistantMic,
    #[cfg(feature = "assistant")]
    AssistantScreen,
    #[cfg(feature = "assistant")]
    AssistantSend,
    #[cfg(feature = "assistant")]
    AssistantAnswer,
    #[cfg(feature = "assistant")]
    AssistantApprove,
    #[cfg(feature = "assistant")]
    AssistantDeny,
    #[cfg(feature = "assistant")]
    ContextAssistant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BubbleAssignment {
    Primary,
    Secondary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlEmphasis {
    Borderless,
    Subtle,
    Prominent,
    Accent,
    Disabled,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElementKind {
    Artwork {
        artwork: Artwork,
        track_revision: u64,
    },
    Label {
        text: String,
        font: Font,
        center: bool,
        muted: bool,
    },
    Transport {
        command: Transport,
        emphasis: ControlEmphasis,
    },
    Button {
        label: String,
        icon: Option<Symbol>,
        emphasis: ControlEmphasis,
        show_label: bool,
    },
    Symbol {
        symbol: Symbol,
    },
    Slider {
        fill: u16,
        accent: bool,
        thumb: bool,
    },
    ShelfChip {
        name: String,
        ext: String,
        size_label: String,
        is_dir: bool,
    },
    Divider,
    NoteSurface {
        lines: Vec<String>,
        placeholder: bool,
        editing: bool,
    },
}

/// One persistent visual and interactive element inside the liquid island.
#[derive(Clone, Debug, PartialEq)]
pub struct LiquidElement {
    pub id: ElementId,
    pub bubble: BubbleAssignment,
    pub bounds: FRect,
    pub action: Option<Action>,
    pub accessible_name: &'static str,
    pub enabled: bool,
    /// Minimum interpolated shell size required before this secondary element emerges.
    pub min_shell_width: f32,
    pub min_shell_height: f32,
    /// Optional parent element whose current rect serves as emergence/collapse origin.
    pub anchor: Option<ElementId>,
    pub kind: ElementKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceSpec {
    pub rect: FRect,
    pub corner_radius: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverZone {
    #[default]
    None,
    Primary,
    Secondary,
}

/// Target scene produced by `layout::build_scene` from current model state.
#[derive(Clone, Debug, PartialEq)]
pub struct LiquidScene {
    pub visible: bool,
    pub primary: SurfaceSpec,
    pub secondary: Option<SurfaceSpec>,
    pub split_active: bool,
    pub expanded_primary: bool,
    pub expanded_secondary: bool,
    pub track_revision: u64,
    pub active_card: Card,
    pub active_device: Option<u8>,
    pub completion_glow: bool,
    pub drop_receptive: bool,
    pub media_playing: bool,
    pub ambient_artwork: Option<Artwork>,
    pub elements: Vec<LiquidElement>,
}

/// Per-element runtime snapshot emitted by `PhysicsEngine` for single-pass rendering & hit testing.
#[derive(Clone, Debug)]
pub struct AnimatedElement {
    pub element: LiquidElement,
    pub bounds: FRect,
    pub opacity: f32,
    pub scale: f32,
    pub press_compression: f32,
    pub retiring: bool,
}

#[derive(Clone, Debug)]
pub struct MotionSnapshot {
    pub visible: bool,
    pub primary: SurfaceSpec,
    pub secondary: Option<SurfaceSpec>,
    pub bubble_separation: f32,
    pub surface_tension: f32,
    pub hover_ack: f32,
    pub proximity_glow: f32,
    pub highlight_intensity: f32,
    pub blur_approx: f32,
    pub artwork_size: f32,
    pub content_opacity: f32,
    pub content_offset: [f32; 2],
    pub artwork_swap: f32,
    pub ambient_weight: f32,
    pub drop_receptive: f32,
    pub completion_flash: f32,
    pub previous_artwork: Option<Artwork>,
    pub current_artwork: Option<Artwork>,
    pub elements: Vec<AnimatedElement>,
    pub settled: bool,
}

/// Pointer, focus, and proximity state passed to physics & material shading.
#[derive(Clone, Copy, Debug, Default)]
pub struct PointerState {
    pub inside_canvas: bool,
    pub scene_pos: [f32; 2],
    pub proximity: f32,
    pub hover_zone: HoverZone,
    pub hot: Option<ElementId>,
    pub pressed: Option<ElementId>,
    pub focused: Option<ElementId>,
}

/// Optical tokens resolved from the skin + Windows transparency state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidTheme {
    pub base_surface: Color,
    pub secondary_surface: Color,
    pub primary_text: Color,
    pub secondary_text: Color,
    pub accent: Color,
    pub highlight: Color,
    pub shadow: Color,
    pub opacity: f32,
    pub tint_strength: f32,
    pub edge_highlight: f32,
    pub reflection_strength: f32,
    pub shadow_strength: f32,
    pub opaque_fallback: bool,
}

impl LiquidTheme {
    pub fn resolve(skin: &Skin, windows_transparency: bool) -> Self {
        let low_contrast = skin.foreground.contrast(skin.background) < 7.0;
        let mono_solid = skin.accent == skin.foreground
            && matches!(
                (skin.background.0, skin.foreground.0),
                (0, 0xffffff) | (0xffffff, 0)
            );
        let opaque_fallback = match skin.material.glass_mode {
            GlassMode::Opaque => true,
            GlassMode::Glass => false,
            GlassMode::Adaptive => !windows_transparency || low_contrast || mono_solid,
        };
        let default_obs = skin.background == Color(0x0c0a09) && skin.accent == Color(0xc9e59b);
        Self {
            base_surface: if default_obs {
                Color(0x0b0908)
            } else {
                skin.background
            },
            secondary_surface: if default_obs {
                Color(0x161312)
            } else {
                skin.surface
            },
            primary_text: if default_obs {
                Color(0xf7f5f5)
            } else {
                skin.foreground
            },
            secondary_text: if default_obs {
                Color(0xaaa1a1)
            } else {
                skin.muted
            },
            accent: if default_obs {
                Color(0xc9e893)
            } else {
                skin.accent
            },
            highlight: Color(0xffffff),
            shadow: Color(0x000000),
            opacity: if opaque_fallback {
                1.0
            } else {
                skin.material.opacity
            },
            tint_strength: skin.material.tint_strength,
            edge_highlight: skin.material.edge_highlight,
            reflection_strength: skin.material.reflection_strength,
            shadow_strength: skin.material.shadow_strength,
            opaque_fallback,
        }
    }
}

/// Optional desktop backdrop used when rendering `#15` visual evidence sheets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperBackdrop {
    Transparent,
    DarkDesktop,
    LightDesktop,
}

/// Query Windows transparency preference without requiring continuous desktop capture.
pub fn windows_transparency_enabled() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::core::w;
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &raw mut size,
        )
    };
    if status == 0 { value != 0 } else { true }
}

/// Bounding canvas window geometry mapping Scene DIPs into device pixels.
#[derive(Clone, Copy, Debug)]
pub struct CanvasFrame {
    pub dpi: i32,
    pub margin_dip: f32,
    pub origin_dip: [f32; 2],
    pub width_px: i32,
    pub height_px: i32,
    pub screen_pos: [i32; 2],
}

impl CanvasFrame {
    pub fn screen_point(self) -> POINT {
        POINT {
            x: self.screen_pos[0],
            y: self.screen_pos[1],
        }
    }
}

/// Stabilizes measured title/artist widths against small jitter so the shell
/// never twitches on minor spacing changes or changing timer digits.
#[derive(Clone, Debug, Default)]
pub struct LayoutHysteresis {
    pub last_title: String,
    pub title_width_dip: f32,
    pub last_body_title: String,
    pub body_title_width_dip: f32,
    pub last_artist: String,
    pub artist_width_dip: f32,
}

/// Snapshot of application & interaction state fed into content-driven layout.
pub struct LayoutInput<'a> {
    pub view: inv_island::View<'a>,
    pub details: &'a inv_island::Details<'a>,
    pub pinned: bool,
    pub hover_zone: HoverZone,
    pub artwork: Option<&'a Artwork>,
    pub clock_text: &'a str,
    pub skin: &'a Skin,
    pub dpi: i32,
    pub work_width_dip: f32,
    pub track_revision: u64,
    pub active_device: Option<u8>,
    pub settings_failed: bool,
    pub status: Option<&'static str>,
    pub context_open: bool,
    pub media_pulse_phase: Option<u8>,
}

/// Signed distance and gradient returned by `sdf::SdfShape::eval` in Scene DIPs.
/// Negative `distance` is inside the glass surface; positive is outside.
#[derive(Clone, Copy, Debug, Default)]
pub struct SdfSample {
    pub distance: f32,
    pub normal: [f32; 2],
    pub primary_weight: f32,
    pub secondary_weight: f32,
}
