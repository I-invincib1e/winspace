//! Content-driven geometry, shared-element layout, and progressive disclosure
//! for the `--liquid` presentation layer.

use super::super::panel::{Action, Font, Symbol};
use super::types::{
    BubbleAssignment, ControlEmphasis, ElementId, ElementKind, FRect, HoverZone, LayoutHysteresis,
    LayoutInput, LiquidElement, LiquidScene, SurfaceSpec,
};
use crate::skin::Skin;
use inv_island::{
    Card, Completion, Countdown, Details, HudKind, Media, NOTE_CAP, Playback, SHELF_CAP,
    TimerAction, Transport, View,
};

const HYSTERESIS_THRESHOLD_DIP: f32 = 6.0;
const DOCK_CARDS: [Card; 4] = [Card::Activity, Card::Controls, Card::Shelf, Card::Note];

/// Build the target `LiquidScene` in Scene DIPs for the current model state.
///
/// Scene origin `(0.0, 0.0)` sits at the horizontal center and top anchor of
/// the Primary surface (`primary.rect.x = -w * 0.5, primary.rect.y = 0.0`).
pub fn build_scene(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    if matches!(input.view, View::Hidden) {
        return hidden_scene(input);
    }

    // Active drag-over takes priority over regular non-completion states so
    // the drop target immediately expands toward the pointer.
    if !matches!(input.view, View::Complete(_))
        && (input.details.shelf_drag_over
            || matches!(input.view, View::Hud(HudKind::ShelfDrop { .. })))
    {
        let count = match input.view {
            View::Hud(HudKind::ShelfDrop { count }) => count,
            _ => input.details.shelf.len(),
        };
        return build_shelf_drop(input, count, measure);
    }

    match input.view {
        View::Hidden => hidden_scene(input),
        View::Idle => build_idle(input, measure),
        View::Music(media) => {
            if input.details.media_pulse {
                build_pulse_music(hysteresis, input, media, measure)
            } else {
                build_compact_music(hysteresis, input, media, measure)
            }
        }
        View::Focus(timer) => build_focus(input, timer, measure),
        View::MusicAndFocus(media, timer) => {
            if input.skin.interaction.split_activities && !input.pinned {
                build_music_and_focus_split(hysteresis, input, media, timer, measure)
            } else {
                build_music_and_focus_merged(hysteresis, input, media, timer, measure)
            }
        }
        View::Hud(kind) => build_hud(input, kind, measure),
        View::Expanded {
            media,
            focus,
            actions,
        } => match input.details.card {
            Card::Activity => {
                if let Some(media) = media {
                    if let Some(timer) = focus
                        && input.skin.interaction.split_activities
                        && !input.pinned
                    {
                        return build_music_and_focus_split(
                            hysteresis, input, media, timer, measure,
                        );
                    }
                    build_expanded_music_card(
                        hysteresis, input, media, focus, actions, true, measure,
                    )
                } else {
                    build_focus_card(input, focus, actions, measure)
                }
            }
            Card::Controls => build_controls_card(input, measure),
            Card::Shelf => build_shelf_card(input, measure),
            Card::Note => build_note_card(input, measure),
            #[cfg(feature = "assistant")]
            Card::Assistant => build_assistant_scene(
                hysteresis,
                input,
                &crate::assistant::AssistantView::default(),
                measure,
            ),
        },
        View::Complete(completion) => build_complete(input, completion, measure),
    }
}

fn hidden_scene(input: &LayoutInput<'_>) -> LiquidScene {
    LiquidScene {
        visible: false,
        primary: SurfaceSpec::default(),
        secondary: None,
        split_active: false,
        expanded_primary: false,
        expanded_secondary: false,
        track_revision: input.track_revision,
        active_card: Card::Activity,
        active_device: input.active_device,
        completion_glow: false,
        drop_receptive: false,
        media_playing: false,
        ambient_artwork: None,
        elements: Vec::new(),
    }
}

fn base_scene(input: &LayoutInput<'_>, active_card: Card, media: Option<&Media>) -> LiquidScene {
    let ambient_artwork = if input.skin.show_artwork && media.is_some() {
        input.artwork.cloned()
    } else {
        None
    };
    LiquidScene {
        visible: true,
        primary: SurfaceSpec::default(),
        secondary: None,
        split_active: false,
        expanded_primary: false,
        expanded_secondary: false,
        track_revision: input.track_revision,
        active_card,
        active_device: input.active_device,
        completion_glow: false,
        drop_receptive: false,
        media_playing: media.is_some_and(|m| m.playback == Playback::Playing),
        ambient_artwork,
        elements: Vec::new(),
    }
}

fn skin_bounds(skin: &Skin, work_width_dip: f32) -> (f32, f32) {
    let min_w = (skin.geometry.minimum_width as f32).max(64.0);
    let max_work = if work_width_dip.is_finite() && work_width_dip > 0.0 {
        (work_width_dip - 32.0).max(min_w)
    } else {
        skin.geometry.maximum_width as f32
    };
    let max_w = (skin.geometry.maximum_width as f32)
        .min(max_work)
        .max(min_w);
    (min_w, max_w)
}

fn clamp_width(raw: f32, skin: &Skin, work_width_dip: f32) -> f32 {
    let (min_w, max_w) = skin_bounds(skin, work_width_dip);
    raw.clamp(min_w, max_w)
}

fn primary_surface(skin: &Skin, w: f32, h: f32, compact: bool) -> SurfaceSpec {
    SurfaceSpec {
        rect: FRect::new(-w * 0.5, 0.0, w, h),
        corner_radius: surface_radius(skin, h, compact),
    }
}

fn surface_radius(skin: &Skin, height: f32, compact: bool) -> f32 {
    if skin.radius <= 0 || height <= 0.0 {
        return 0.0;
    }
    let max_r = height * 0.5;
    let curv = skin.geometry.corner_curvature.clamp(0.0, 1.0);
    if compact {
        let skin_cap = if skin.radius < 18 {
            (skin.radius as f32).max(4.0)
        } else {
            max_r
        };
        let scale = (curv / 0.88).clamp(0.25, 1.0);
        (max_r * scale).min(skin_cap).min(max_r)
    } else {
        let base = (skin.radius as f32 * 1.38).clamp(10.0, 26.0);
        let scale = 0.45 + 0.55 * (curv / 0.88).min(1.15);
        (base * scale).min(max_r)
    }
}

fn shell_pad(skin: &Skin, compact: bool) -> f32 {
    let p = skin.geometry.padding as f32;
    if compact {
        (p * 0.72).clamp(8.0, 14.0)
    } else {
        p.clamp(10.0, 22.0)
    }
}

fn sanitize_measure(w: f32) -> f32 {
    if w.is_finite() && w > 0.0 { w } else { 0.0 }
}

fn stabilize_width(last_text: &mut String, cached_w: &mut f32, text: &str, measured_w: f32) -> f32 {
    let measured_w = sanitize_measure(measured_w);
    if text.is_empty() {
        last_text.clear();
        *cached_w = 0.0;
        return 0.0;
    }
    if *cached_w <= 0.0 || (*cached_w - measured_w).abs() >= HYSTERESIS_THRESHOLD_DIP {
        *last_text = text.to_owned();
        *cached_w = measured_w;
    } else if last_text != text {
        *last_text = text.to_owned();
    }
    *cached_w
}

fn measure_stable_digits(
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
    font: Font,
    seconds: Option<u64>,
) -> f32 {
    let template = match seconds {
        Some(s) if s >= 6000 => "888:88",
        _ => "88:88",
    };
    sanitize_measure(measure(font, template).0).max(40.0)
}

fn has_artwork(input: &LayoutInput<'_>) -> bool {
    input.skin.show_artwork && input.artwork.is_some()
}

fn toggle_transport(media: &Media) -> Transport {
    match media.playback {
        Playback::Playing => Transport::Pause,
        Playback::Paused => Transport::Play,
    }
}

fn control_enabled(media: &Media, cmd: Transport) -> bool {
    media.controls().any(|available| available == cmd)
}

fn digits(timer: Countdown) -> String {
    format!("{:02}:{:02}", timer.seconds / 60, timer.seconds % 60)
}

fn clock_ms(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024. * 1024. * 1024.))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn file_ext(name: &str, is_dir: bool) -> String {
    if is_dir {
        return "DIR".into();
    }
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && !ext.is_empty()
    {
        return ext.chars().take(4).collect::<String>().to_ascii_uppercase();
    }
    "FILE".into()
}

fn action_accessible_name(action: Action) -> &'static str {
    use TimerAction::*;
    match action {
        Action::Media(Transport::Previous) => "Previous track",
        Action::Media(Transport::Play) => "Play media",
        Action::Media(Transport::Pause) => "Pause media",
        Action::Media(Transport::Next) => "Next track",
        Action::Timer(Start) => "Start 25 minute focus timer",
        Action::Timer(StartFive) => "Start 5 minute focus timer",
        Action::Timer(Pause) => "Pause focus timer",
        Action::Timer(Resume) => "Resume focus timer",
        Action::Timer(Cancel) => "Cancel focus timer",
        Action::Timer(Done(_)) => "Dismiss focus completion",
        Action::Timer(Extend(_)) => "Extend focus by 5 minutes",
        Action::Card(Card::Activity) => "Show Activity card",
        Action::Card(Card::Controls) => "Show Controls card",
        Action::Card(Card::Shelf) => "Show File Shelf card",
        Action::Card(Card::Note) => "Show Quick Note card",
        #[cfg(feature = "assistant")]
        Action::Card(Card::Assistant) => "Show Assistant card",
        Action::ContextMenu => "More options and navigation",
        Action::HideTen => "Hide island for 10 minutes",
        Action::Seek => "Media playback progress",
        Action::Volume => "Master output volume",
        Action::Mute => "Toggle audio mute",
        Action::Brightness => "Display brightness",
        Action::OutputDevice(_) => "Select audio output device",
        Action::OpenMixer => "Open Windows Volume Mixer",
        Action::OpenBluetooth => "Open Windows Bluetooth settings",
        Action::ShelfReveal(..) => "Show file in Explorer",
        Action::ShelfRemove(..) => "Remove file from shelf",
        Action::ShelfPaste => "Paste one local file from Explorer",
        Action::Jump(Card::Shelf) => "Open staged files",
        Action::Jump(_) => "Open saved note",
        Action::ShelfClear => "Clear all staged files",
        Action::NoteEditFocus => "Edit quick note",
        Action::NotePaste => "Paste clipboard into note",
        Action::NoteCopy => "Copy note to clipboard",
        Action::NoteClear => "Clear quick note",
        #[cfg(feature = "assistant")]
        Action::AssistantMic => "Record voice prompt",
        #[cfg(feature = "assistant")]
        Action::AssistantToggleScreen => "Toggle screen capture",
        #[cfg(feature = "assistant")]
        Action::AssistantPromptFocus => "Edit assistant prompt",
        #[cfg(feature = "assistant")]
        Action::AssistantSend => "Send assistant prompt",
        #[cfg(feature = "assistant")]
        Action::AssistantApprove => "Approve planned actions",
        #[cfg(feature = "assistant")]
        Action::AssistantDeny => "Deny planned actions",
    }
}

fn timer_caption(action: TimerAction) -> &'static str {
    use TimerAction::*;
    match action {
        Start => "Start 25 min",
        StartFive => "Start 5 min",
        Pause => "Pause",
        Resume => "Resume",
        Cancel => "Cancel",
        Done(_) => "Done",
        Extend(_) => "+5 min",
    }
}

fn card_title(card: Card) -> &'static str {
    match card {
        Card::Activity => "Activity",
        Card::Controls => "Controls",
        Card::Shelf => "Shelf",
        Card::Note => "Notes",
        #[cfg(feature = "assistant")]
        Card::Assistant => "Assistant",
    }
}

fn elem(
    id: ElementId,
    bubble: BubbleAssignment,
    bounds: FRect,
    action: Option<Action>,
    accessible_name: &'static str,
    enabled: bool,
    kind: ElementKind,
) -> LiquidElement {
    LiquidElement {
        id,
        bubble,
        bounds,
        action,
        accessible_name,
        enabled,
        min_shell_width: 0.0,
        min_shell_height: 0.0,
        anchor: None,
        kind,
    }
}

fn with_emergence(
    mut el: LiquidElement,
    anchor: ElementId,
    min_shell_width: f32,
    min_shell_height: f32,
) -> LiquidElement {
    el.anchor = Some(anchor);
    el.min_shell_width = min_shell_width;
    el.min_shell_height = min_shell_height;
    el
}

/// Gate an emerging element inside `Primary` so it only fades in once the
/// animated shell is wide and tall enough to enclose `el.bounds` without clipping.
fn emerge_in_primary(
    el: LiquidElement,
    anchor: ElementId,
    surface_w: f32,
    surface_h: f32,
    base_min_w: f32,
    base_min_h: f32,
) -> LiquidElement {
    let fit_w = 2.0 * el.bounds.x.abs().max(el.bounds.right().abs()) + 6.0;
    let fit_h = el.bounds.bottom() + 4.0;
    let min_w = fit_w.max(base_min_w).min(surface_w * 0.96);
    let min_h = fit_h.max(base_min_h).min(surface_h * 0.96);
    with_emergence(el, anchor, min_w, min_h)
}

fn privacy_dots_width(details: &Details<'_>) -> f32 {
    let count = usize::from(details.privacy.camera) + usize::from(details.privacy.mic);
    if count == 0 {
        0.0
    } else {
        count as f32 * 10.0 + 6.0
    }
}

fn append_privacy_dots(
    elements: &mut Vec<LiquidElement>,
    details: &Details<'_>,
    start_x: f32,
    cy: f32,
) {
    let mut x = start_x;
    if details.privacy.camera {
        elements.push(elem(
            ElementId::PrivacyDot(0),
            BubbleAssignment::Primary,
            FRect::new(x, cy - 4.0, 8.0, 8.0),
            None,
            "Camera active",
            false,
            ElementKind::Symbol {
                symbol: Symbol::PrivacyDot(0x4ade80),
            },
        ));
        x += 10.0;
    }
    if details.privacy.mic {
        elements.push(elem(
            ElementId::PrivacyDot(1),
            BubbleAssignment::Primary,
            FRect::new(x, cy - 4.0, 8.0, 8.0),
            None,
            "Microphone active",
            false,
            ElementKind::Symbol {
                symbol: Symbol::PrivacyDot(0xfbbf24),
            },
        ));
    }
}

fn append_top_right_privacy_dots(
    elements: &mut Vec<LiquidElement>,
    details: &Details<'_>,
    primary: FRect,
) {
    let count = usize::from(details.privacy.camera) + usize::from(details.privacy.mic);
    if count == 0 {
        return;
    }
    let start_x = primary.right() - 12.0 - (count as f32 * 10.0);
    append_privacy_dots(elements, details, start_x, 7.0);
}

fn dock_extra_height(input: &LayoutInput<'_>, _has_note_actions: bool) -> f32 {
    if !input.pinned {
        return 0.0;
    }
    let dock_h = 36.0;
    let context_h = if input.context_open { 34.0 } else { 0.0 };
    dock_h + context_h
}

/// Progressive disclosure dock (`DockButton(0..4)` + `ContextMenuTrigger`),
/// plus `ContextHide` (and optional Note clipboard actions) when `context_open`.
fn append_dock_and_context(
    elements: &mut Vec<LiquidElement>,
    input: &LayoutInput<'_>,
    primary: FRect,
    dock_y: f32,
    active_card: Card,
    media_playing: bool,
) {
    if !input.pinned {
        return;
    }
    let btn_h = 28.0;
    let trigger_w = 28.0;
    let right_margin = 14.0;
    let gap_avail = (primary.w - 12.0 - right_margin - trigger_w - 6.0).max(60.0);
    let (btn_w, gap) = if 4.0 * 30.0 + 3.0 * 8.0 <= gap_avail {
        (30.0, 8.0)
    } else {
        let g = 4.0;
        (((gap_avail - 3.0 * g) / 4.0).max(16.0), g)
    };
    let total_dock_w = 4.0 * btn_w + 3.0 * gap;
    let max_dock_right = primary.right() - right_margin - trigger_w - 6.0;
    let dock_x0 = (primary.cx() - total_dock_w * 0.5)
        .min(max_dock_right - total_dock_w)
        .max(primary.x + 12.0);

    for (idx, card) in DOCK_CARDS.into_iter().enumerate() {
        let icon = match card {
            Card::Activity => Some(Symbol::Wave(media_playing)),
            Card::Controls => Some(Symbol::Brightness),
            Card::Shelf => Some(Symbol::Shelf),
            Card::Note => None,
            #[cfg(feature = "assistant")]
            Card::Assistant => None,
        };
        let emphasis = if card == active_card {
            ControlEmphasis::Subtle
        } else {
            ControlEmphasis::Borderless
        };
        let x = dock_x0 + idx as f32 * (btn_w + gap);
        let action = Action::Card(card);
        elements.push(emerge_in_primary(
            elem(
                ElementId::DockButton(idx as u8),
                BubbleAssignment::Primary,
                FRect::new(x, dock_y, btn_w, btn_h),
                Some(action),
                action_accessible_name(action),
                true,
                ElementKind::Button {
                    label: card_title(card).into(),
                    icon,
                    emphasis,
                    show_label: false,
                },
            ),
            ElementId::DockButton(0),
            primary.w,
            primary.h,
            200.0,
            64.0,
        ));
    }

    let trigger_x = primary.right() - right_margin - trigger_w;
    elements.push(emerge_in_primary(
        elem(
            ElementId::ContextMenuTrigger,
            BubbleAssignment::Primary,
            FRect::new(trigger_x, dock_y, trigger_w, btn_h),
            Some(Action::ContextMenu),
            action_accessible_name(Action::ContextMenu),
            true,
            ElementKind::Button {
                label: "⋯".into(),
                icon: None,
                emphasis: if input.context_open {
                    ControlEmphasis::Subtle
                } else {
                    ControlEmphasis::Borderless
                },
                show_label: true,
            },
        ),
        ElementId::DockButton(0),
        primary.w,
        primary.h,
        200.0,
        64.0,
    ));

    if input.context_open {
        let ctx_y = dock_y + btn_h + 6.0;
        let ctx_h = 26.0;
        if active_card == Card::Note {
            let note_nonempty = !input.details.note.is_empty();
            let avail_ctx_w = (primary.right() - 14.0 - (primary.x + 14.0)).max(120.0);
            let hide_w = (avail_ctx_w * 0.34).clamp(72.0, 96.0);
            let chip_w = ((avail_ctx_w - hide_w - 18.0) / 3.0).clamp(38.0, 56.0);
            let mut x = primary.x + 14.0;
            let specs = [
                (ElementId::NotePaste, Action::NotePaste, "Paste", true),
                (ElementId::NoteCopy, Action::NoteCopy, "Copy", note_nonempty),
                (
                    ElementId::NoteClear,
                    Action::NoteClear,
                    "Clear",
                    note_nonempty,
                ),
            ];
            for (id, action, label, enabled) in specs {
                elements.push(emerge_in_primary(
                    elem(
                        id,
                        BubbleAssignment::Primary,
                        FRect::new(x, ctx_y, chip_w, ctx_h),
                        Some(action),
                        action_accessible_name(action),
                        enabled,
                        ElementKind::Button {
                            label: label.into(),
                            icon: None,
                            emphasis: if enabled {
                                ControlEmphasis::Subtle
                            } else {
                                ControlEmphasis::Disabled
                            },
                            show_label: true,
                        },
                    ),
                    ElementId::ContextMenuTrigger,
                    primary.w,
                    primary.h,
                    220.0,
                    90.0,
                ));
                x += chip_w + 6.0;
            }
            elements.push(emerge_in_primary(
                elem(
                    ElementId::ContextHide,
                    BubbleAssignment::Primary,
                    FRect::new(primary.right() - 14.0 - hide_w, ctx_y, hide_w, ctx_h),
                    Some(Action::HideTen),
                    action_accessible_name(Action::HideTen),
                    true,
                    ElementKind::Button {
                        label: "Hide 10 min".into(),
                        icon: None,
                        emphasis: ControlEmphasis::Borderless,
                        show_label: true,
                    },
                ),
                ElementId::ContextMenuTrigger,
                primary.w,
                primary.h,
                220.0,
                90.0,
            ));
        } else {
            let hide_w = 98.0_f32.min((primary.w - 28.0).max(48.0));
            #[cfg(feature = "assistant")]
            {
                let asst_w = 88.0_f32.min((primary.w - 36.0 - hide_w).max(48.0));
                if primary.w >= hide_w + asst_w + 36.0 {
                    elements.push(emerge_in_primary(
                        elem(
                            ElementId::ContextAssistant,
                            BubbleAssignment::Primary,
                            FRect::new(primary.x + 14.0, ctx_y, asst_w, ctx_h),
                            Some(Action::Card(Card::Assistant)),
                            action_accessible_name(Action::Card(Card::Assistant)),
                            active_card != Card::Assistant,
                            ElementKind::Button {
                                label: "Assistant".into(),
                                icon: None,
                                emphasis: if active_card == Card::Assistant {
                                    ControlEmphasis::Disabled
                                } else {
                                    ControlEmphasis::Subtle
                                },
                                show_label: true,
                            },
                        ),
                        ElementId::ContextMenuTrigger,
                        primary.w,
                        primary.h,
                        200.0,
                        84.0,
                    ));
                }
            }
            elements.push(emerge_in_primary(
                elem(
                    ElementId::ContextHide,
                    BubbleAssignment::Primary,
                    FRect::new(primary.right() - 14.0 - hide_w, ctx_y, hide_w, ctx_h),
                    Some(Action::HideTen),
                    action_accessible_name(Action::HideTen),
                    true,
                    ElementKind::Button {
                        label: "Hide 10 min".into(),
                        icon: None,
                        emphasis: ControlEmphasis::Subtle,
                        show_label: true,
                    },
                ),
                ElementId::ContextMenuTrigger,
                primary.w,
                primary.h,
                200.0,
                84.0,
            ));
        }
    }
}

/// State A: Dormant capsule (~86-98 x 26-28 DIP), expanding on hover or pin
/// to offer the focus timer.
fn build_idle(
    input: &LayoutInput<'_>,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    if input.hover_zone == HoverZone::Primary || input.pinned {
        return build_focus_card(input, None, &[TimerAction::Start], measure);
    }

    let mut scene = base_scene(input, Card::Activity, None);
    let clock_w = measure_stable_digits(measure, Font::Clock, None);
    let dots_w = privacy_dots_width(input.details);
    let pad_x = 10.0;
    let mark_w = 16.0;
    let gap = 5.0;
    let raw_w = pad_x + mark_w + gap + clock_w + dots_w + pad_x;
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);
    let h = 28.0;
    let primary = primary_surface(input.skin, w, h, true);
    scene.primary = primary;

    let r = primary.rect;
    let mark_x = r.x + pad_x;
    scene.elements.push(elem(
        ElementId::DormantMark,
        BubbleAssignment::Primary,
        FRect::new(mark_x, (h - mark_w) * 0.5, mark_w, mark_w),
        None,
        "INV Island",
        false,
        ElementKind::Symbol {
            symbol: Symbol::Signal,
        },
    ));

    let time_x = mark_x + mark_w + gap;
    let time_w = (r.right() - pad_x - dots_w - time_x).max(0.0);
    if time_w >= 16.0 {
        scene.elements.push(elem(
            ElementId::DormantTime,
            BubbleAssignment::Primary,
            FRect::new(time_x, 0.0, time_w, h),
            None,
            "Current time",
            false,
            ElementKind::Label {
                text: input.clock_text.to_owned(),
                font: Font::Clock,
                center: true,
                muted: false,
            },
        ));
    }

    append_privacy_dots(
        &mut scene.elements,
        input.details,
        r.right() - pad_x - dots_w + 6.0,
        h * 0.5,
    );
    scene
}

/// State B: Compact Music capsule with content-driven title sizing.
fn build_compact_music(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    media: &Media,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, Some(media));
    let show_art = has_artwork(input);
    let raw_title_w = measure(Font::Title, &media.title).0;
    let title_w = stabilize_width(
        &mut hysteresis.last_title,
        &mut hysteresis.title_width_dip,
        &media.title,
        raw_title_w,
    );

    let h = 36.0;
    let pad = shell_pad(input.skin, true);
    let art_size = 24.0;
    let left_chrome = if show_art { 6.0 + art_size + 8.0 } else { pad };
    let dots_w = privacy_dots_width(input.details);
    let wave_w = 16.0;
    let play_w = 28.0;
    let right_chrome = 6.0 + wave_w + 4.0 + play_w + dots_w + 6.0;
    let raw_w = left_chrome + title_w.max(24.0) + 6.0 + right_chrome;
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);

    let primary = primary_surface(input.skin, w, h, true);
    scene.primary = primary;
    populate_compact_music_elements(
        &mut scene.elements,
        input,
        media,
        primary.rect,
        BubbleAssignment::Primary,
    );
    scene
}

fn populate_compact_music_elements(
    elements: &mut Vec<LiquidElement>,
    input: &LayoutInput<'_>,
    media: &Media,
    rect: FRect,
    bubble: BubbleAssignment,
) {
    let h = rect.h;
    let pad = shell_pad(input.skin, true);
    let show_art = has_artwork(input);
    let art_size = 24.0;

    let text_left = if show_art {
        if let Some(art) = input.artwork {
            elements.push(elem(
                ElementId::MediaArtwork,
                bubble,
                FRect::new(rect.x + 6.0, (h - art_size) * 0.5, art_size, art_size),
                None,
                "Album artwork",
                false,
                ElementKind::Artwork {
                    artwork: art.clone(),
                    track_revision: input.track_revision,
                },
            ));
        }
        rect.x + 6.0 + art_size + 8.0
    } else {
        rect.x + pad
    };

    let dots_w = if bubble == BubbleAssignment::Primary {
        privacy_dots_width(input.details)
    } else {
        0.0
    };
    let play_size = 28.0;
    let play_x = rect.right() - 6.0 - dots_w - play_size;
    let wave_size = 16.0;
    let wave_x = play_x - 4.0 - wave_size;
    let title_w = (wave_x - 6.0 - text_left).max(0.0);

    if title_w >= 8.0 {
        elements.push(elem(
            ElementId::MediaTitle,
            bubble,
            FRect::new(text_left, 0.0, title_w, h),
            None,
            "Media title",
            false,
            ElementKind::Label {
                text: media.title.clone(),
                font: Font::Title,
                center: false,
                muted: false,
            },
        ));
    }

    let playing = media.playback == Playback::Playing;
    let wave_symbol = match input.media_pulse_phase {
        Some(phase) if playing => Symbol::Pulse(phase),
        _ => Symbol::Wave(playing),
    };
    if wave_x >= text_left - 2.0 {
        elements.push(elem(
            ElementId::MediaWaveform,
            bubble,
            FRect::new(wave_x, (h - wave_size) * 0.5, wave_size, wave_size),
            None,
            if playing { "Playing" } else { "Paused" },
            false,
            ElementKind::Symbol {
                symbol: wave_symbol,
            },
        ));
    }

    let cmd = toggle_transport(media);
    let action = Action::Media(cmd);
    elements.push(elem(
        ElementId::MediaPlayback,
        bubble,
        FRect::new(play_x, (h - play_size) * 0.5, play_size, play_size),
        Some(action),
        action_accessible_name(action),
        control_enabled(media, cmd),
        ElementKind::Transport {
            command: cmd,
            emphasis: ControlEmphasis::Borderless,
        },
    ));

    if bubble == BubbleAssignment::Primary && dots_w > 0.0 {
        append_privacy_dots(
            elements,
            input.details,
            rect.right() - 6.0 - dots_w + 6.0,
            h * 0.5,
        );
    }
}

/// Brief track-change pulse notification for live media changes.
fn build_pulse_music(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    media: &Media,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, Some(media));
    scene.expanded_primary = true;
    let show_art = has_artwork(input);

    let raw_title_w = measure(Font::Title, &media.title).0;
    let title_w = stabilize_width(
        &mut hysteresis.last_title,
        &mut hysteresis.title_width_dip,
        &media.title,
        raw_title_w,
    );
    let artist_w = if let Some(artist) = &media.artist {
        let raw = measure(Font::Muted, artist).0;
        stabilize_width(
            &mut hysteresis.last_artist,
            &mut hysteresis.artist_width_dip,
            artist,
            raw,
        )
    } else {
        0.0
    };

    let h = 58.0;
    let pad = shell_pad(input.skin, false);
    let art_size = 38.0;
    let left_chrome = if show_art {
        10.0 + art_size + 10.0
    } else {
        pad
    };
    let dots_w = privacy_dots_width(input.details);
    let text_w = title_w.max(artist_w + 22.0).max(96.0);
    let raw_w = left_chrome + text_w + 12.0 + 36.0 + dots_w + 12.0;
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);

    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;

    let sync_w = if show_art {
        (w - 20.0).min(w * 0.94).max(0.0)
    } else {
        (w * 0.85).min(w * 0.94)
    };
    let text_left = if show_art {
        if let Some(art) = input.artwork {
            scene.elements.push(with_emergence(
                elem(
                    ElementId::MediaArtwork,
                    BubbleAssignment::Primary,
                    FRect::new(r.x + 10.0, 10.0, art_size, art_size),
                    None,
                    "Album artwork",
                    false,
                    ElementKind::Artwork {
                        artwork: art.clone(),
                        track_revision: input.track_revision,
                    },
                ),
                ElementId::MediaPlayback,
                sync_w,
                48.0,
            ));
        }
        r.x + 10.0 + art_size + 10.0
    } else {
        r.x + pad
    };

    let play_size = 36.0;
    let play_x = r.right() - 12.0 - dots_w - play_size;
    let avail_w = (play_x - 10.0 - text_left).max(0.0);
    let sync_anchor = if show_art {
        ElementId::MediaArtwork
    } else {
        ElementId::MediaPlayback
    };

    if avail_w >= 8.0 {
        scene.elements.push(with_emergence(
            elem(
                ElementId::MediaTitle,
                BubbleAssignment::Primary,
                FRect::new(text_left, 9.0, avail_w, 22.0),
                None,
                "Media title",
                false,
                ElementKind::Label {
                    text: media.title.clone(),
                    font: Font::Title,
                    center: false,
                    muted: false,
                },
            ),
            sync_anchor,
            sync_w,
            48.0,
        ));
    }

    let playing = media.playback == Playback::Playing;
    let wave_symbol = match input.media_pulse_phase {
        Some(phase) if playing => Symbol::Pulse(phase),
        _ => Symbol::Wave(playing),
    };
    scene.elements.push(with_emergence(
        elem(
            ElementId::MediaWaveform,
            BubbleAssignment::Primary,
            FRect::new(text_left, 33.0, 16.0, 16.0),
            None,
            if playing { "Playing" } else { "Paused" },
            false,
            ElementKind::Symbol {
                symbol: wave_symbol,
            },
        ),
        sync_anchor,
        sync_w,
        48.0,
    ));

    if let Some(artist) = &media.artist
        && avail_w > 22.0
    {
        scene.elements.push(with_emergence(
            elem(
                ElementId::MediaArtist,
                BubbleAssignment::Primary,
                FRect::new(text_left + 22.0, 31.0, (avail_w - 22.0).max(8.0), 18.0),
                None,
                "Media artist",
                false,
                ElementKind::Label {
                    text: artist.clone(),
                    font: Font::Muted,
                    center: false,
                    muted: true,
                },
            ),
            ElementId::MediaTitle,
            sync_w,
            48.0,
        ));
    }

    let cmd = toggle_transport(media);
    let action = Action::Media(cmd);
    scene.elements.push(elem(
        ElementId::MediaPlayback,
        BubbleAssignment::Primary,
        FRect::new(play_x, (h - play_size) * 0.5, play_size, play_size),
        Some(action),
        action_accessible_name(action),
        control_enabled(media, cmd),
        ElementKind::Transport {
            command: cmd,
            emphasis: ControlEmphasis::Prominent,
        },
    ));

    if dots_w > 0.0 {
        append_privacy_dots(
            &mut scene.elements,
            input.details,
            r.right() - 12.0 - dots_w + 6.0,
            h * 0.5,
        );
    }
    scene
}

/// State C (and expanded Primary in State D): Expanded Music card with artwork,
/// artist, borderless prev/next, prominent play/pause, timeline, and optional focus row.
fn build_expanded_music_card(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    media: &Media,
    focus: Option<Countdown>,
    actions: &[TimerAction],
    include_focus_row: bool,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, Some(media));
    scene.expanded_primary = true;

    let show_art = has_artwork(input);
    let (raw_title_w, title_height) = measure(Font::Title, &media.title);
    let title_w = stabilize_width(
        &mut hysteresis.last_title,
        &mut hysteresis.title_width_dip,
        &media.title,
        raw_title_w,
    );
    let artist_w = if let Some(artist) = &media.artist {
        let raw = measure(Font::Muted, artist).0;
        stabilize_width(
            &mut hysteresis.last_artist,
            &mut hysteresis.artist_width_dip,
            artist,
            raw,
        )
    } else {
        0.0
    };

    let pad = shell_pad(input.skin, false);
    let art_size = 52.0;
    let left_chrome = if show_art { pad + art_size + 12.0 } else { pad };
    let transport_w = 32.0 + 4.0 + 38.0 + 4.0 + 32.0 + pad;
    let text_w = title_w.max(artist_w).max(48.0);
    let offer = include_focus_row && focus.is_none() && !input.pinned;
    let min_card_w = if offer {
        let caption = timer_caption(actions.first().copied().unwrap_or(TimerAction::Start));
        pad * 2.0 + measure(Font::Muted, "Focus timer").0 + measure(Font::Body, caption).0 + 68.0
    } else if include_focus_row {
        344.0
    } else {
        0.0
    };
    let raw_w = (left_chrome + text_w + 12.0 + transport_w).max(min_card_w);
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);
    let art_size = art_size.min((w - pad - transport_w - 72.0).max(24.0));

    let has_timeline = input.details.timeline.is_some_and(|tl| tl.duration_ms > 0);
    let title_h = title_height.max(22.0);
    let artist_h = if let Some(artist) = &media.artist {
        measure(Font::Muted, artist).1.max(17.0) + 3.0
    } else {
        0.0
    };
    let row_h = (title_h + artist_h)
        .max(38.0)
        .max(if show_art { art_size } else { 0.0 });
    let mid = 14.0 + row_h * 0.5;
    let timeline_y = 14.0 + row_h + 8.0;
    let divider_y = timeline_y + if has_timeline { 26.0 } else { 4.0 };
    let mut h = if include_focus_row {
        divider_y + 46.0
    } else {
        divider_y + 6.0
    };
    let dock_y = h;
    if include_focus_row {
        h += dock_extra_height(input, false);
    }

    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;

    let text_left = if show_art {
        if let Some(art) = input.artwork {
            scene.elements.push(elem(
                ElementId::MediaArtwork,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, mid - art_size * 0.5, art_size, art_size),
                None,
                "Album artwork",
                false,
                ElementKind::Artwork {
                    artwork: art.clone(),
                    track_revision: input.track_revision,
                },
            ));
        }
        r.x + pad + art_size + 12.0
    } else {
        r.x + pad
    };

    let next_x = r.right() - pad - 32.0;
    let play_x = next_x - 4.0 - 38.0;
    let prev_x = play_x - 4.0 - 32.0;
    let avail_text_w = (prev_x - 10.0 - text_left).max(0.0);

    let title_y = mid - (title_h + artist_h) * 0.5;
    if avail_text_w >= 8.0 {
        scene.elements.push(elem(
            ElementId::MediaTitle,
            BubbleAssignment::Primary,
            FRect::new(text_left, title_y, avail_text_w, title_h),
            None,
            "Media title",
            false,
            ElementKind::Label {
                text: media.title.clone(),
                font: Font::Title,
                center: false,
                muted: false,
            },
        ));

        if let Some(artist) = &media.artist {
            scene.elements.push(emerge_in_primary(
                elem(
                    ElementId::MediaArtist,
                    BubbleAssignment::Primary,
                    FRect::new(
                        text_left,
                        title_y + title_h + 3.0,
                        avail_text_w,
                        artist_h - 3.0,
                    ),
                    None,
                    "Media artist",
                    false,
                    ElementKind::Label {
                        text: artist.clone(),
                        font: Font::Muted,
                        center: false,
                        muted: true,
                    },
                ),
                ElementId::MediaTitle,
                w,
                h,
                200.0,
                96.0,
            ));
        }
    }

    let transport_min_w = (w * 0.92).max(310.0);
    let transport_min_h = (h * 0.84).max(116.0);

    if prev_x >= r.x + pad {
        let prev_action = Action::Media(Transport::Previous);
        scene.elements.push(emerge_in_primary(
            elem(
                ElementId::MediaPrevious,
                BubbleAssignment::Primary,
                FRect::new(prev_x, mid - 16.0, 32.0, 32.0),
                Some(prev_action),
                action_accessible_name(prev_action),
                control_enabled(media, Transport::Previous),
                ElementKind::Transport {
                    command: Transport::Previous,
                    emphasis: ControlEmphasis::Borderless,
                },
            ),
            ElementId::MediaPlayback,
            w,
            h,
            transport_min_w,
            transport_min_h,
        ));
    }

    let play_cmd = toggle_transport(media);
    let play_action = Action::Media(play_cmd);
    scene.elements.push(elem(
        ElementId::MediaPlayback,
        BubbleAssignment::Primary,
        FRect::new(play_x, mid - 19.0, 38.0, 38.0),
        Some(play_action),
        action_accessible_name(play_action),
        control_enabled(media, play_cmd),
        ElementKind::Transport {
            command: play_cmd,
            emphasis: ControlEmphasis::Prominent,
        },
    ));

    let next_action = Action::Media(Transport::Next);
    scene.elements.push(emerge_in_primary(
        elem(
            ElementId::MediaNext,
            BubbleAssignment::Primary,
            FRect::new(next_x, mid - 16.0, 32.0, 32.0),
            Some(next_action),
            action_accessible_name(next_action),
            control_enabled(media, Transport::Next),
            ElementKind::Transport {
                command: Transport::Next,
                emphasis: ControlEmphasis::Borderless,
            },
        ),
        ElementId::MediaPlayback,
        w,
        h,
        transport_min_w,
        transport_min_h,
    ));

    if let Some(tl) = input.details.timeline
        && tl.duration_ms > 0
    {
        let remaining_ms = tl.duration_ms.saturating_sub(tl.position_ms);
        let long_timeline = tl.duration_ms >= 6_000_000 || tl.position_ms >= 6_000_000;
        let time_template = if long_timeline { "-888:88" } else { "-88:88" };
        let time_w = measure(Font::Caption, time_template)
            .0
            .ceil()
            .max(if long_timeline { 48.0 } else { 40.0 });
        let fill = ((tl.position_ms.min(tl.duration_ms) * 1000) / tl.duration_ms) as u16;
        let slider_x = r.x + pad + time_w + 4.0;
        let slider_w = (w - pad * 2.0 - time_w * 2.0 - 8.0).max(12.0);

        scene.elements.push(emerge_in_primary(
            elem(
                ElementId::MediaElapsed,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, timeline_y, time_w, 16.0),
                None,
                "Elapsed time",
                false,
                ElementKind::Label {
                    text: clock_ms(tl.position_ms),
                    font: Font::Caption,
                    center: false,
                    muted: false,
                },
            ),
            ElementId::MediaProgress,
            w,
            h,
            240.0,
            82.0,
        ));

        scene.elements.push(emerge_in_primary(
            elem(
                ElementId::MediaProgress,
                BubbleAssignment::Primary,
                FRect::new(slider_x, timeline_y + 2.0, slider_w, 12.0),
                None,
                action_accessible_name(Action::Seek),
                false,
                ElementKind::Slider {
                    fill,
                    accent: true,
                    thumb: false,
                },
            ),
            ElementId::MediaTitle,
            w,
            h,
            240.0,
            82.0,
        ));

        scene.elements.push(emerge_in_primary(
            elem(
                ElementId::MediaRemaining,
                BubbleAssignment::Primary,
                FRect::new(r.right() - pad - time_w, timeline_y, time_w, 16.0),
                None,
                "Remaining time",
                false,
                ElementKind::Label {
                    text: format!("-{}", clock_ms(remaining_ms)),
                    font: Font::Caption,
                    center: false,
                    muted: false,
                },
            ),
            ElementId::MediaProgress,
            w,
            h,
            240.0,
            82.0,
        ));
    }

    if offer {
        // Keep the launch point next to the edge from which the timer detaches.
        let action = actions.first().copied().unwrap_or(TimerAction::Start);
        let caption = timer_caption(action);
        let x = r.right() - pad - 20.0;
        let label_w = (measure(Font::Body, caption).0 + 18.0)
            .max(84.0)
            .min((x - 16.0 - r.x - pad).max(48.0));
        let y = divider_y + 6.0;
        let status_w = (x - label_w - 12.0) - (r.x + pad);
        if status_w >= 16.0 {
            scene.elements.push(emerge_in_primary(
                elem(
                    ElementId::FocusStatus,
                    BubbleAssignment::Primary,
                    FRect::new(r.x + pad, y, status_w, 30.0),
                    None,
                    "Focus timer",
                    false,
                    ElementKind::Label {
                        text: "Focus timer".into(),
                        font: Font::Muted,
                        center: false,
                        muted: true,
                    },
                ),
                ElementId::MediaPlayback,
                w,
                h,
                0.0,
                h * 0.92,
            ));
        }
        for item in [
            elem(
                ElementId::FocusActionPrimary,
                BubbleAssignment::Primary,
                FRect::new((x - label_w - 4.0).max(r.x + pad), y, label_w, 30.0),
                Some(Action::Timer(action)),
                action_accessible_name(Action::Timer(action)),
                true,
                ElementKind::Button {
                    label: caption.into(),
                    icon: None,
                    emphasis: ControlEmphasis::Borderless,
                    show_label: true,
                },
            ),
            elem(
                ElementId::FocusIndicator,
                BubbleAssignment::Primary,
                FRect::new(x, y + 5.0, 20.0, 20.0),
                None,
                "Focus timer",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Timer(None),
                },
            ),
        ] {
            scene.elements.push(emerge_in_primary(
                item,
                ElementId::MediaPlayback,
                w,
                h,
                0.0,
                h * 0.92,
            ));
        }
    } else if include_focus_row {
        scene.elements.push(elem(
            ElementId::Divider,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, divider_y, (w - pad * 2.0).max(40.0), 1.0),
            None,
            "",
            false,
            ElementKind::Divider,
        ));
        append_focus_row(
            &mut scene.elements,
            r,
            pad,
            divider_y + 8.0,
            focus,
            actions,
            BubbleAssignment::Primary,
            focus.is_none(),
            measure,
        );
        append_dock_and_context(
            &mut scene.elements,
            input,
            r,
            dock_y,
            Card::Activity,
            scene.media_playing,
        );
    }

    append_top_right_privacy_dots(&mut scene.elements, input.details, r);
    scene
}

#[allow(clippy::too_many_arguments)]
fn append_focus_row(
    elements: &mut Vec<LiquidElement>,
    rect: FRect,
    pad: f32,
    row_y: f32,
    focus: Option<Countdown>,
    actions: &[TimerAction],
    bubble: BubbleAssignment,
    emerge_indicator: bool,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) {
    let icon_size = 28.0;
    let mut indicator = elem(
        ElementId::FocusIndicator,
        bubble,
        FRect::new(rect.x + pad, row_y + 2.0, icon_size, icon_size),
        None,
        "Focus timer",
        false,
        ElementKind::Symbol {
            symbol: Symbol::Timer(focus),
        },
    );
    if emerge_indicator {
        indicator = emerge_in_primary(
            indicator,
            ElementId::MediaArtwork,
            rect.w,
            rect.h,
            200.0,
            96.0,
        );
    }
    elements.push(indicator);

    let text_x = rect.x + pad + icon_size + 10.0;
    let mut right_edge = rect.right() - pad;

    let sec_layout = actions.get(1).copied().map(|secondary_cmd| {
        let sec_w = if rect.w < 260.0 { 54.0 } else { 64.0 };
        let sec_x = right_edge - sec_w;
        right_edge = sec_x - 6.0;
        (secondary_cmd, sec_x, sec_w)
    });

    let prim_layout = actions.first().copied().map(|primary_cmd| {
        let prim_w = match primary_cmd {
            TimerAction::Start | TimerAction::StartFive => {
                if rect.w < 260.0 {
                    88.0
                } else {
                    104.0
                }
            }
            _ => {
                if rect.w < 260.0 {
                    66.0
                } else {
                    76.0
                }
            }
        };
        let prim_x = right_edge - prim_w;
        right_edge = prim_x - 8.0;
        (primary_cmd, prim_x, prim_w)
    });

    // Push FocusActionPrimary before FocusActionSecondary for natural left-to-right Tab / UIA order.
    if let Some((primary_cmd, prim_x, prim_w)) = prim_layout {
        let action = Action::Timer(primary_cmd);
        elements.push(emerge_in_primary(
            elem(
                ElementId::FocusActionPrimary,
                bubble,
                FRect::new(prim_x, row_y + 1.0, prim_w, 30.0),
                Some(action),
                action_accessible_name(action),
                true,
                ElementKind::Button {
                    label: timer_caption(primary_cmd).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Accent,
                    show_label: true,
                },
            ),
            ElementId::FocusIndicator,
            rect.w,
            rect.h,
            200.0,
            48.0,
        ));
    }

    if let Some((secondary_cmd, sec_x, sec_w)) = sec_layout {
        let action = Action::Timer(secondary_cmd);
        elements.push(emerge_in_primary(
            elem(
                ElementId::FocusActionSecondary,
                bubble,
                FRect::new(sec_x, row_y + 1.0, sec_w, 30.0),
                Some(action),
                action_accessible_name(action),
                true,
                ElementKind::Button {
                    label: timer_caption(secondary_cmd).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Borderless,
                    show_label: true,
                },
            ),
            ElementId::FocusActionPrimary,
            rect.w,
            rect.h,
            200.0,
            70.0,
        ));
    }

    let status_anchor = if emerge_indicator {
        ElementId::MediaTitle
    } else {
        ElementId::FocusIndicator
    };
    let label_w = (right_edge - text_x).max(0.0);
    if label_w >= 12.0 {
        if let Some(timer) = focus {
            let _ = measure_stable_digits(measure, Font::Countdown, Some(timer.seconds));
            elements.push(emerge_in_primary(
                elem(
                    ElementId::FocusStatus,
                    bubble,
                    FRect::new(text_x, row_y - 1.0, label_w, 14.0),
                    None,
                    "Focus status",
                    false,
                    ElementKind::Label {
                        text: if timer.paused { "Paused" } else { "Focus" }.into(),
                        font: Font::Muted,
                        center: false,
                        muted: true,
                    },
                ),
                status_anchor,
                rect.w,
                rect.h,
                180.0,
                48.0,
            ));
            let mut remaining = elem(
                ElementId::FocusRemaining,
                bubble,
                FRect::new(text_x, row_y + 13.0, label_w, 20.0),
                None,
                "Remaining time",
                false,
                ElementKind::Label {
                    text: digits(timer),
                    font: Font::Countdown,
                    center: false,
                    muted: false,
                },
            );
            if emerge_indicator {
                remaining =
                    emerge_in_primary(remaining, status_anchor, rect.w, rect.h, 180.0, 48.0);
            }
            elements.push(remaining);
        } else {
            elements.push(emerge_in_primary(
                elem(
                    ElementId::FocusStatus,
                    bubble,
                    FRect::new(text_x, row_y, label_w, 32.0),
                    None,
                    "Focus timer",
                    false,
                    ElementKind::Label {
                        text: "Focus timer".into(),
                        font: Font::Title,
                        center: false,
                        muted: false,
                    },
                ),
                status_anchor,
                rect.w,
                rect.h,
                180.0,
                48.0,
            ));
        }
    }
}

/// Focus-only compact or expanded state (`View::Focus`).
fn build_focus(
    input: &LayoutInput<'_>,
    timer: Countdown,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    if input.hover_zone == HoverZone::Primary || input.pinned {
        let actions: &[TimerAction] = if timer.paused {
            &[TimerAction::Resume, TimerAction::Cancel]
        } else {
            &[TimerAction::Pause, TimerAction::Cancel]
        };
        return build_focus_card(input, Some(timer), actions, measure);
    }

    let mut scene = base_scene(input, Card::Activity, None);
    let status_str = if timer.paused { "Paused" } else { "Focus" };
    let status_w = sanitize_measure(measure(Font::Muted, "Paused").0)
        .max(sanitize_measure(measure(Font::Muted, "Focus").0))
        .max(42.0);
    let digits_w = measure_stable_digits(measure, Font::Digits, Some(timer.seconds));
    let dots_w = privacy_dots_width(input.details);
    let pad = shell_pad(input.skin, true);
    let raw_w = pad + 18.0 + 6.0 + status_w + 6.0 + digits_w + dots_w + pad;
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);
    let h = 36.0;
    let primary = primary_surface(input.skin, w, h, true);
    scene.primary = primary;

    let r = primary.rect;
    scene.elements.push(elem(
        ElementId::FocusIndicator,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, 9.0, 18.0, 18.0),
        None,
        "Focus timer",
        false,
        ElementKind::Symbol {
            symbol: Symbol::Timer(Some(timer)),
        },
    ));
    let status_x = r.x + pad + 24.0;
    scene.elements.push(elem(
        ElementId::FocusStatus,
        BubbleAssignment::Primary,
        FRect::new(status_x, 0.0, status_w, h),
        None,
        "Focus status",
        false,
        ElementKind::Label {
            text: status_str.into(),
            font: Font::Muted,
            center: false,
            muted: true,
        },
    ));
    let digits_x = status_x + status_w + 6.0;
    let avail_digits_w = (r.right() - pad - dots_w - digits_x).max(0.0);
    if avail_digits_w >= 16.0 {
        scene.elements.push(elem(
            ElementId::FocusRemaining,
            BubbleAssignment::Primary,
            FRect::new(digits_x, 0.0, avail_digits_w, h),
            None,
            "Remaining time",
            false,
            ElementKind::Label {
                text: digits(timer),
                font: Font::Digits,
                center: true,
                muted: false,
            },
        ));
    }
    append_privacy_dots(
        &mut scene.elements,
        input.details,
        r.right() - pad - dots_w + 6.0,
        h * 0.5,
    );
    scene
}

/// Expanded Focus card (from Dormant hover/pin, Focus hover/pin, or Expanded without media).
fn build_focus_card(
    input: &LayoutInput<'_>,
    focus: Option<Countdown>,
    actions: &[TimerAction],
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, None);
    scene.expanded_primary = true;

    let pad = shell_pad(input.skin, false);
    let label_w = if let Some(timer) = focus {
        measure_stable_digits(measure, Font::Countdown, Some(timer.seconds)).max(60.0)
    } else {
        sanitize_measure(measure(Font::Title, "Focus timer").0).max(86.0)
    };
    let btns_w = if actions.len() > 1 { 150.0 } else { 108.0 };
    let min_for_dock = if input.pinned { 290.0 } else { 256.0 };
    let raw_w = (pad * 2.0 + 28.0 + 10.0 + label_w + 12.0 + btns_w).max(min_for_dock);
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);

    let dock_y = 56.0;
    let h = dock_y + dock_extra_height(input, false);
    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;

    append_focus_row(
        &mut scene.elements,
        r,
        pad,
        12.0,
        focus,
        actions,
        BubbleAssignment::Primary,
        false,
        measure,
    );
    append_dock_and_context(&mut scene.elements, input, r, dock_y, Card::Activity, false);
    append_top_right_privacy_dots(&mut scene.elements, input.details, r);
    scene
}

/// State D: Split Music (Primary) + Focus (Secondary) with independent hover expansion.
fn build_music_and_focus_split(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    media: &Media,
    timer: Countdown,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let spacing = input.skin.geometry.bubble_spacing as f32;
    let (min_w, max_w) = skin_bounds(input.skin, input.work_width_dip);

    let expand_primary = input.hover_zone == HoverZone::Primary;
    let expand_secondary = input.hover_zone == HoverZone::Secondary;

    // Measure secondary bubble dimensions first so we can keep both bubbles inside work_width_dip.
    let digits_w = measure_stable_digits(measure, Font::Digits, Some(timer.seconds));
    let (sec_w, sec_h) = if expand_secondary {
        // Reserve the wider pause/resume caption so toggling never moves Cancel.
        let status_w = measure(Font::Muted, "Paused").0.max(44.0);
        let top_w = 14.0 + 24.0 + 10.0 + status_w.max(digits_w) + 14.0;
        let btn_w = measure(Font::Body, "Resume")
            .0
            .max(measure(Font::Body, "Cancel").0)
            + 24.0;
        let btn_row_w = 36.0 + 2.0 * btn_w;
        (top_w.max(btn_row_w).clamp(184.0, 260.0), 90.0)
    } else {
        let compact_w = (9.0 + 16.0 + 7.0 + digits_w + 10.0).clamp(80.0, 114.0);
        (compact_w, 36.0)
    };

    let work_cap_w = if input.work_width_dip.is_finite() && input.work_width_dip > 0.0 {
        (input.work_width_dip - 32.0 - (sec_w + spacing) * 2.0).max(min_w)
    } else {
        max_w
    };
    let effective_max_w = max_w.min(work_cap_w).max(min_w);

    let mut scene = if expand_primary {
        let mut s =
            build_expanded_music_card(hysteresis, input, media, Some(timer), &[], false, measure);
        if s.primary.rect.w > effective_max_w {
            let clamped = effective_max_w;
            let mut clamped_input_skin = input.skin.clone();
            clamped_input_skin.geometry.maximum_width = clamped.round() as i32;
            let temp_input = LayoutInput {
                skin: &clamped_input_skin,
                ..*input
            };
            s = build_expanded_music_card(
                hysteresis,
                &temp_input,
                media,
                Some(timer),
                &[],
                false,
                measure,
            );
        }
        s
    } else {
        let mut s = build_compact_music(hysteresis, input, media, measure);
        if s.primary.rect.w > effective_max_w {
            let rect = FRect::new(-effective_max_w * 0.5, 0.0, effective_max_w, 36.0);
            s.primary.rect = rect;
            s.elements.clear();
            populate_compact_music_elements(
                &mut s.elements,
                input,
                media,
                rect,
                BubbleAssignment::Primary,
            );
        }
        s
    };

    scene.split_active = true;
    scene.expanded_primary = expand_primary;
    scene.expanded_secondary = expand_secondary;

    let sec_rect = FRect::new(scene.primary.rect.right() + spacing, 0.0, sec_w, sec_h);
    scene.secondary = Some(SurfaceSpec {
        rect: sec_rect,
        corner_radius: surface_radius(input.skin, sec_h, !expand_secondary),
    });

    if expand_secondary {
        let pad = 14.0;
        let icon_size = 24.0;
        scene.elements.push(elem(
            ElementId::FocusIndicator,
            BubbleAssignment::Secondary,
            FRect::new(sec_rect.x + pad, 14.0, icon_size, icon_size),
            None,
            "Focus timer",
            false,
            ElementKind::Symbol {
                symbol: Symbol::Timer(Some(timer)),
            },
        ));
        let text_x = sec_rect.x + pad + icon_size + 10.0;
        let text_w = (sec_rect.right() - pad - text_x).max(48.0);
        scene.elements.push(with_emergence(
            elem(
                ElementId::FocusStatus,
                BubbleAssignment::Secondary,
                FRect::new(text_x, 11.0, text_w, 14.0),
                None,
                "Focus status",
                false,
                ElementKind::Label {
                    text: if timer.paused { "Paused" } else { "Focus" }.into(),
                    font: Font::Muted,
                    center: false,
                    muted: true,
                },
            ),
            ElementId::FocusIndicator,
            150.0,
            64.0,
        ));
        scene.elements.push(elem(
            ElementId::FocusRemaining,
            BubbleAssignment::Secondary,
            FRect::new(text_x, 25.0, text_w, 20.0),
            None,
            "Remaining time",
            false,
            ElementKind::Label {
                text: digits(timer),
                font: Font::Digits,
                center: false,
                muted: false,
            },
        ));

        let btn_y = 51.0;
        let btn_h = 28.0;
        let half_w = (sec_w - pad * 2.0 - 8.0) * 0.5;
        let primary_cmd = if timer.paused {
            TimerAction::Resume
        } else {
            TimerAction::Pause
        };
        let primary_action = Action::Timer(primary_cmd);
        scene.elements.push(with_emergence(
            elem(
                ElementId::FocusActionPrimary,
                BubbleAssignment::Secondary,
                FRect::new(sec_rect.x + pad, btn_y, half_w, btn_h),
                Some(primary_action),
                action_accessible_name(primary_action),
                true,
                ElementKind::Button {
                    label: timer_caption(primary_cmd).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Borderless,
                    show_label: true,
                },
            ),
            ElementId::FocusIndicator,
            150.0,
            64.0,
        ));

        let cancel_action = Action::Timer(TimerAction::Cancel);
        scene.elements.push(with_emergence(
            elem(
                ElementId::FocusActionSecondary,
                BubbleAssignment::Secondary,
                FRect::new(sec_rect.x + pad + half_w + 8.0, btn_y, half_w, btn_h),
                Some(cancel_action),
                action_accessible_name(cancel_action),
                true,
                ElementKind::Button {
                    label: timer_caption(TimerAction::Cancel).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Borderless,
                    show_label: true,
                },
            ),
            ElementId::FocusActionPrimary,
            150.0,
            64.0,
        ));
    } else {
        let show_digits = sec_w >= 62.0;
        let icon_x = if show_digits {
            sec_rect.x + 9.0
        } else {
            sec_rect.cx() - 8.0
        };
        scene.elements.push(with_emergence(
            elem(
                ElementId::FocusIndicator,
                BubbleAssignment::Secondary,
                FRect::new(icon_x, (sec_h - 16.0) * 0.5, 16.0, 16.0),
                None,
                "Focus timer",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Timer(Some(timer)),
                },
            ),
            ElementId::FocusIndicator,
            (sec_w * 0.45).max(24.0).min(sec_w * 0.9),
            sec_h * 0.65,
        ));
        if show_digits {
            let rem_x = icon_x + 16.0 + 7.0;
            let rem_w = (sec_rect.right() - 9.0 - rem_x).max(0.0);
            if rem_w >= 24.0 {
                scene.elements.push(with_emergence(
                    elem(
                        ElementId::FocusRemaining,
                        BubbleAssignment::Secondary,
                        FRect::new(rem_x, 0.0, rem_w, sec_h),
                        None,
                        "Remaining time",
                        false,
                        ElementKind::Label {
                            text: digits(timer),
                            font: Font::Digits,
                            center: false,
                            muted: false,
                        },
                    ),
                    ElementId::FocusIndicator,
                    (sec_w * 0.86).max(62.0).min(sec_w * 0.94),
                    sec_h * 0.85,
                ));
            }
        }
    }

    scene
}

/// Merged Music + Focus pill when `skin.interaction.split_activities == false`.
fn build_music_and_focus_merged(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    media: &Media,
    timer: Countdown,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, Some(media));
    let show_art = has_artwork(input);

    let raw_title_w = measure(Font::Body, &media.title).0;
    let title_w = stabilize_width(
        &mut hysteresis.last_body_title,
        &mut hysteresis.body_title_width_dip,
        &media.title,
        raw_title_w,
    );
    let digits_w = measure_stable_digits(measure, Font::Digits, Some(timer.seconds));
    let dots_w = privacy_dots_width(input.details);

    let h = 36.0;
    let pad = shell_pad(input.skin, true);
    let art_size = 24.0;
    let left_chrome = if show_art { 6.0 + art_size + 8.0 } else { pad };
    let right_chrome = 6.0 + 28.0 + 8.0 + 16.0 + 4.0 + digits_w + dots_w + pad;
    let raw_w = left_chrome + title_w.max(32.0) + 6.0 + right_chrome;
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);

    let primary = primary_surface(input.skin, w, h, true);
    scene.primary = primary;
    let r = primary.rect;

    let text_left = if show_art {
        if let Some(art) = input.artwork {
            scene.elements.push(elem(
                ElementId::MediaArtwork,
                BubbleAssignment::Primary,
                FRect::new(r.x + 6.0, (h - art_size) * 0.5, art_size, art_size),
                None,
                "Album artwork",
                false,
                ElementKind::Artwork {
                    artwork: art.clone(),
                    track_revision: input.track_revision,
                },
            ));
        }
        r.x + 6.0 + art_size + 8.0
    } else {
        r.x + pad
    };

    let digits_x = r.right() - pad - dots_w - digits_w;
    let timer_x = digits_x - 4.0 - 16.0;
    let play_x = timer_x - 8.0 - 28.0;
    let title_box_w = (play_x - 6.0 - text_left).max(0.0);

    if title_box_w >= 8.0 {
        scene.elements.push(elem(
            ElementId::MediaTitle,
            BubbleAssignment::Primary,
            FRect::new(text_left, 0.0, title_box_w, h),
            None,
            "Media title",
            false,
            ElementKind::Label {
                text: media.title.clone(),
                font: Font::Body,
                center: false,
                muted: false,
            },
        ));
    }

    let cmd = toggle_transport(media);
    let action = Action::Media(cmd);
    scene.elements.push(elem(
        ElementId::MediaPlayback,
        BubbleAssignment::Primary,
        FRect::new(play_x, (h - 28.0) * 0.5, 28.0, 28.0),
        Some(action),
        action_accessible_name(action),
        control_enabled(media, cmd),
        ElementKind::Transport {
            command: cmd,
            emphasis: ControlEmphasis::Subtle,
        },
    ));

    scene.elements.push(elem(
        ElementId::FocusIndicator,
        BubbleAssignment::Primary,
        FRect::new(timer_x, (h - 16.0) * 0.5, 16.0, 16.0),
        None,
        "Focus timer",
        false,
        ElementKind::Symbol {
            symbol: Symbol::Timer(Some(timer)),
        },
    ));

    scene.elements.push(elem(
        ElementId::FocusRemaining,
        BubbleAssignment::Primary,
        FRect::new(digits_x, 0.0, digits_w, h),
        None,
        "Remaining time",
        false,
        ElementKind::Label {
            text: digits(timer),
            font: Font::Digits,
            center: true,
            muted: false,
        },
    ));

    append_privacy_dots(
        &mut scene.elements,
        input.details,
        r.right() - pad - dots_w + 6.0,
        h * 0.5,
    );
    scene
}

/// State E: Quick Controls card (pinned), omitting brightness slider whenever
/// `details.brightness` is `None`.
fn build_controls_card(
    input: &LayoutInput<'_>,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Controls, None);
    scene.expanded_primary = true;
    let d = input.details;
    let active_device = input.active_device.or_else(|| {
        d.audio
            .devices
            .iter()
            .take(3)
            .position(|dev| dev.active)
            .map(|i| i as u8)
    });
    scene.active_device = active_device;

    let pad = shell_pad(input.skin, false);
    let ram = format!("{:.1}G", f32::from(d.stats.ram_used_tenths_gb) / 10.0);
    let bat = match (
        d.power.known,
        d.power.percent,
        d.power.charging || d.power.ac,
    ) {
        (true, Some(p), true) => format!(" · {p}% AC"),
        (true, Some(p), false) => format!(" · {p}%"),
        _ => String::new(),
    };
    let stats_text = if input.settings_failed {
        "Couldn't open Windows Settings".to_owned()
    } else {
        format!("CPU {}% · RAM {ram}{bat}", d.stats.cpu_pct)
    };
    let stats_w = sanitize_measure(measure(Font::Caption, &stats_text).0).max(120.0);
    let shown_devices = d.audio.devices.len().min(3);
    let max_dev_w = d
        .audio
        .devices
        .iter()
        .take(3)
        .map(|dev| sanitize_measure(measure(Font::Caption, &dev.name).0) + 34.0)
        .fold(0.0f32, f32::max);
    let devices_row_needed = if shown_devices > 0 {
        pad * 2.0
            + shown_devices as f32 * max_dev_w
            + (shown_devices.saturating_sub(1) as f32) * 6.0
    } else {
        0.0
    };
    let bottom_row_needed = pad * 2.0 + 72.0 + 6.0 + 94.0 + 8.0 + stats_w;
    let w = clamp_width(
        bottom_row_needed.max(devices_row_needed).max(368.0),
        input.skin,
        input.work_width_dip,
    );

    let mut y = 14.0;
    let volume_y = y;
    y += 34.0;

    let brightness_y = d.brightness.map(|b| {
        let by = y;
        y += 34.0;
        (by, b)
    });

    let devices_y = if shown_devices > 0 {
        let dy = y;
        y += 31.0;
        Some(dy)
    } else {
        None
    };

    let shortcuts_y = y;
    y += 30.0;

    let divider_y = y + 4.0;
    let dock_y = divider_y + 8.0;
    let h = dock_y + dock_extra_height(input, false).max(8.0);

    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;
    let inner_w = (w - pad * 2.0).max(80.0);

    // Volume row: read-only speaker icon + unbacked meter
    scene.elements.push(elem(
        ElementId::ControlMute,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, volume_y, 28.0, 28.0),
        None,
        action_accessible_name(Action::Mute),
        false,
        ElementKind::Button {
            label: if d.audio.muted {
                "Muted".into()
            } else {
                format!("{}%", d.audio.volume)
            },
            icon: Some(Symbol::Volume {
                muted: d.audio.muted,
                level: d.audio.volume,
            }),
            emphasis: ControlEmphasis::Disabled,
            show_label: false,
        },
    ));

    let slider_x = r.x + pad + 34.0;
    let slider_w = (r.right() - pad - slider_x).max(24.0);
    scene.elements.push(elem(
        ElementId::ControlVolume,
        BubbleAssignment::Primary,
        FRect::new(slider_x, volume_y + 4.0, slider_w, 20.0),
        None,
        action_accessible_name(Action::Volume),
        false,
        ElementKind::Slider {
            fill: u16::from(d.audio.volume.min(100)) * 10,
            accent: !d.audio.muted && d.audio.available,
            thumb: false,
        },
    ));

    // Brightness meter ONLY when supported by hardware (`details.brightness.is_some()`),
    // aligned identically with the Volume icon + slider column above.
    if let Some((by, pct)) = brightness_y {
        scene.elements.push(elem(
            ElementId::ControlBrightnessIcon,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, by, 28.0, 28.0),
            None,
            action_accessible_name(Action::Brightness),
            false,
            ElementKind::Button {
                label: "Brightness".into(),
                icon: Some(Symbol::Brightness),
                emphasis: ControlEmphasis::Disabled,
                show_label: false,
            },
        ));
        scene.elements.push(elem(
            ElementId::ControlBrightness,
            BubbleAssignment::Primary,
            FRect::new(slider_x, by + 4.0, slider_w, 20.0),
            None,
            action_accessible_name(Action::Brightness),
            false,
            ElementKind::Slider {
                fill: u16::from(pct.min(100)) * 10,
                accent: true,
                thumb: false,
            },
        ));
    }

    // Audio output device indicators (up to 3 devices, read-only until OS switch adapter exists)
    if let Some(dy) = devices_y {
        let gap = 6.0;
        let chip_w = (inner_w - gap * (shown_devices as f32 - 1.0)) / shown_devices as f32;
        for (idx, dev) in d.audio.devices.iter().take(3).enumerate() {
            let cx = r.x + pad + idx as f32 * (chip_w + gap);
            let is_active = active_device == Some(idx as u8) || dev.active;
            scene.elements.push(elem(
                ElementId::ControlDevice(idx as u8),
                BubbleAssignment::Primary,
                FRect::new(cx, dy, chip_w, 25.0),
                None,
                action_accessible_name(Action::OutputDevice(idx as u8)),
                false,
                ElementKind::Button {
                    label: dev.name.clone(),
                    icon: Some(Symbol::Wave(is_active)),
                    emphasis: if is_active {
                        ControlEmphasis::Subtle
                    } else {
                        ControlEmphasis::Borderless
                    },
                    show_label: true,
                },
            ));
        }
    }

    // Windows Settings shortcuts + telemetry
    let mixer_w = if inner_w < 240.0 { 60.0 } else { 72.0 };
    let bt_w = if inner_w < 240.0 { 82.0 } else { 94.0 };
    scene.elements.push(elem(
        ElementId::ControlMixer,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, shortcuts_y, mixer_w, 24.0),
        Some(Action::OpenMixer),
        action_accessible_name(Action::OpenMixer),
        true,
        ElementKind::Button {
            label: "Mixer".into(),
            icon: Some(Symbol::Volume {
                muted: false,
                level: 80,
            }),
            emphasis: ControlEmphasis::Subtle,
            show_label: true,
        },
    ));
    let bt_x = r.x + pad + mixer_w + 6.0;
    scene.elements.push(elem(
        ElementId::ControlBluetooth,
        BubbleAssignment::Primary,
        FRect::new(bt_x, shortcuts_y, bt_w, 24.0),
        Some(Action::OpenBluetooth),
        action_accessible_name(Action::OpenBluetooth),
        true,
        ElementKind::Button {
            label: "Bluetooth".into(),
            icon: Some(Symbol::Signal),
            emphasis: ControlEmphasis::Subtle,
            show_label: true,
        },
    ));
    let stats_x = bt_x + bt_w + 8.0;
    let stats_box_w = (r.right() - pad - stats_x).max(0.0);
    if stats_box_w >= 24.0 {
        scene.elements.push(elem(
            ElementId::ControlStats,
            BubbleAssignment::Primary,
            FRect::new(stats_x, shortcuts_y, stats_box_w, 24.0),
            None,
            "System statistics",
            false,
            ElementKind::Label {
                text: stats_text,
                font: Font::Caption,
                center: false,
                muted: true,
            },
        ));
    }

    if input.pinned {
        scene.elements.push(elem(
            ElementId::Divider,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, divider_y, inner_w, 1.0),
            None,
            "",
            false,
            ElementKind::Divider,
        ));
        append_dock_and_context(&mut scene.elements, input, r, dock_y, Card::Controls, false);
    }

    append_top_right_privacy_dots(&mut scene.elements, input.details, r);
    scene
}

/// State F (drag-over / `HudKind::ShelfDrop`): Drop-receptive expanded target.
fn build_shelf_drop(
    input: &LayoutInput<'_>,
    count: usize,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Shelf, None);
    scene.drop_receptive = true;
    scene.expanded_primary = true;

    let title = if count == 0 {
        "Drop a file on the shelf".to_owned()
    } else {
        format!("Drop to add ({count} staged)")
    };
    let subtitle = "One local file · Original stays in place";
    let title_w = sanitize_measure(measure(Font::Title, &title).0).max(168.0);
    let sub_w = sanitize_measure(measure(Font::Muted, subtitle).0).max(196.0);
    let pad = shell_pad(input.skin, false);
    let raw_w = (pad * 2.0 + 36.0 + title_w.max(sub_w)).max(296.0);
    let w = clamp_width(raw_w, input.skin, input.work_width_dip);
    let h = 84.0;

    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;
    let inner_w = (w - pad * 2.0).max(80.0);

    scene.elements.push(elem(
        ElementId::ShelfDropZone,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, 12.0, inner_w, 38.0),
        None,
        "Drop a file on the shelf",
        false,
        ElementKind::Button {
            label: title,
            icon: Some(Symbol::Shelf),
            emphasis: ControlEmphasis::Subtle,
            show_label: true,
        },
    ));
    scene.elements.push(elem(
        ElementId::ShelfHint,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, 54.0, inner_w, 18.0),
        None,
        "Shelf hint",
        false,
        ElementKind::Label {
            text: subtitle.into(),
            font: Font::Muted,
            center: true,
            muted: true,
        },
    ));
    scene
}

/// State F (`Card::Shelf`): Clean horizontal badge arrangement without table clutter.
fn build_shelf_card(
    input: &LayoutInput<'_>,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Shelf, None);
    scene.expanded_primary = true;
    let d = input.details;
    let n = d.shelf.len().min(SHELF_CAP);
    let pad = shell_pad(input.skin, false);

    let w = clamp_width(
        if n >= 2 { 436.0 } else { 368.0 },
        input.skin,
        input.work_width_dip,
    );
    let header_y = 14.0;
    let content_y = 46.0;
    let chip_h = if n >= 2 { 42.0 } else { 38.0 };
    let row_gap = 6.0;

    let content_h = if n == 0 {
        56.0
    } else if n == 1 {
        chip_h + 4.0
    } else {
        let rows = n.div_ceil(2) as f32;
        rows * chip_h + (rows - 1.0) * row_gap + 4.0
    };

    let divider_y = content_y + content_h + 6.0;
    let dock_y = divider_y + 8.0;
    let h = dock_y + dock_extra_height(input, false).max(8.0);

    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;
    let inner_w = (w - pad * 2.0).max(80.0);

    let paste_w = if inner_w < 240.0 { 68.0 } else { 78.0 };
    let clear_w = if inner_w < 240.0 { 48.0 } else { 54.0 };
    let clear_x = r.right() - pad - clear_w;
    let paste_x = clear_x - 6.0 - paste_w;
    let hint_w = (paste_x - 8.0 - (r.x + pad)).max(0.0);
    let header_text = input
        .status
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Shelf  {n}/{SHELF_CAP}"));
    let _ = measure(Font::Title, &header_text);

    if hint_w >= 24.0 {
        scene.elements.push(elem(
            ElementId::ShelfHint,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, header_y, hint_w, 24.0),
            None,
            "File shelf status",
            false,
            ElementKind::Label {
                text: header_text,
                font: if input.status.is_some() {
                    Font::Caption
                } else {
                    Font::Title
                },
                center: false,
                muted: input.status.is_some(),
            },
        ));
    }

    scene.elements.push(elem(
        ElementId::ShelfPaste,
        BubbleAssignment::Primary,
        FRect::new(paste_x, header_y, paste_w, 24.0),
        Some(Action::ShelfPaste),
        action_accessible_name(Action::ShelfPaste),
        n < SHELF_CAP,
        ElementKind::Button {
            label: "Paste file".into(),
            icon: None,
            emphasis: if n < SHELF_CAP {
                ControlEmphasis::Subtle
            } else {
                ControlEmphasis::Disabled
            },
            show_label: true,
        },
    ));

    scene.elements.push(elem(
        ElementId::ShelfClear,
        BubbleAssignment::Primary,
        FRect::new(clear_x, header_y, clear_w, 24.0),
        Some(Action::ShelfClear),
        action_accessible_name(Action::ShelfClear),
        n > 0,
        ElementKind::Button {
            label: "Clear".into(),
            icon: None,
            emphasis: if n > 0 {
                ControlEmphasis::Subtle
            } else {
                ControlEmphasis::Disabled
            },
            show_label: true,
        },
    ));

    if n == 0 {
        scene.elements.push(elem(
            ElementId::ShelfDropZone,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, content_y, inner_w, 52.0),
            None,
            "Drop a file on the shelf",
            false,
            ElementKind::Button {
                label: "Drag a file here or paste from Explorer".into(),
                icon: Some(Symbol::Shelf),
                emphasis: ControlEmphasis::Subtle,
                show_label: true,
            },
        ));
    } else if n == 1 {
        let item = &d.shelf[0];
        let rem_w = 28.0;
        let chip_w = (inner_w - rem_w - 4.0).max(28.0);
        let reveal_action = Action::ShelfReveal(0, d.shelf_revision);
        scene.elements.push(elem(
            ElementId::ShelfItem(0),
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, content_y, chip_w, chip_h),
            Some(reveal_action),
            action_accessible_name(reveal_action),
            true,
            ElementKind::ShelfChip {
                name: item.name.clone(),
                ext: file_ext(&item.name, item.is_dir),
                size_label: if item.is_dir {
                    "Folder".into()
                } else {
                    format_bytes(item.size_bytes)
                },
                is_dir: item.is_dir,
            },
        ));
        let rem_action = Action::ShelfRemove(0, d.shelf_revision);
        scene.elements.push(with_emergence(
            elem(
                ElementId::ShelfRemove(0),
                BubbleAssignment::Primary,
                FRect::new(
                    r.x + pad + chip_w + 4.0,
                    content_y + (chip_h - rem_w) * 0.5,
                    rem_w,
                    rem_w,
                ),
                Some(rem_action),
                action_accessible_name(rem_action),
                true,
                ElementKind::Button {
                    label: "×".into(),
                    icon: None,
                    emphasis: ControlEmphasis::Borderless,
                    show_label: true,
                },
            ),
            ElementId::ShelfItem(0),
            160.0,
            60.0,
        ));
    } else {
        let col_gap = 8.0;
        let slot_w = (inner_w - col_gap) * 0.5;
        let rem_w = 28.0;
        let chip_w = (slot_w - rem_w - 2.0).max(28.0);
        for (idx, item) in d.shelf.iter().take(SHELF_CAP).enumerate() {
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            let sx = r.x + pad + col * (slot_w + col_gap);
            let sy = content_y + row * (chip_h + row_gap);
            let reveal_action = Action::ShelfReveal(idx as u8, d.shelf_revision);
            scene.elements.push(elem(
                ElementId::ShelfItem(idx as u8),
                BubbleAssignment::Primary,
                FRect::new(sx, sy, chip_w, chip_h),
                Some(reveal_action),
                action_accessible_name(reveal_action),
                true,
                ElementKind::ShelfChip {
                    name: item.name.clone(),
                    ext: file_ext(&item.name, item.is_dir),
                    size_label: if item.is_dir {
                        "Folder".into()
                    } else {
                        format_bytes(item.size_bytes)
                    },
                    is_dir: item.is_dir,
                },
            ));
            let rem_action = Action::ShelfRemove(idx as u8, d.shelf_revision);
            scene.elements.push(with_emergence(
                elem(
                    ElementId::ShelfRemove(idx as u8),
                    BubbleAssignment::Primary,
                    FRect::new(sx + chip_w + 2.0, sy + (chip_h - rem_w) * 0.5, rem_w, rem_w),
                    Some(rem_action),
                    action_accessible_name(rem_action),
                    true,
                    ElementKind::Button {
                        label: "×".into(),
                        icon: None,
                        emphasis: ControlEmphasis::Borderless,
                        show_label: true,
                    },
                ),
                ElementId::ShelfItem(idx as u8),
                200.0,
                60.0,
            ));
        }
    }

    if input.pinned {
        scene.elements.push(elem(
            ElementId::Divider,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, divider_y, inner_w, 1.0),
            None,
            "",
            false,
            ElementKind::Divider,
        ));
        append_dock_and_context(&mut scene.elements, input, r, dock_y, Card::Shelf, false);
    }

    append_top_right_privacy_dots(&mut scene.elements, input.details, r);
    scene
}

/// State G (`Card::Note`): Clean writing surface without permanent button rows.
/// `NotePaste`, `NoteCopy`, `NoteClear` are exposed ONLY when `input.context_open`.
fn build_note_card(
    input: &LayoutInput<'_>,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Note, None);
    scene.expanded_primary = true;
    let d = input.details;
    let pad = shell_pad(input.skin, false);
    let w = clamp_width(368.0, input.skin, input.work_width_dip);
    let inner_w = (w - pad * 2.0).max(80.0);

    let (wrapped_lines, hidden_lines) = note_lines(
        d.note,
        d.note_editing.then_some(d.caret),
        (inner_w - 26.0).max(40.0),
        measure,
    );
    let placeholder = d.note.is_empty() && !d.note_editing;
    let display_lines = if placeholder {
        vec!["Click here to write…".into()]
    } else {
        wrapped_lines
    };
    let surface_h = (16.0 + 18.0 * display_lines.len().max(2) as f32).clamp(52.0, 96.0);

    let header_y = 14.0;
    let surface_y = 42.0;
    let divider_y = surface_y + surface_h + 10.0;
    let dock_y = divider_y + 8.0;
    let h = dock_y + dock_extra_height(input, true).max(8.0);

    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;

    scene.elements.push(elem(
        ElementId::NoteHeader,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, header_y, 112.0, 22.0),
        None,
        "Quick note",
        false,
        ElementKind::Label {
            text: "Quick note".into(),
            font: Font::Title,
            center: false,
            muted: false,
        },
    ));

    let hint = if let Some(status) = input.status {
        status.to_owned()
    } else if d.note.len() >= NOTE_CAP {
        "Note full".into()
    } else if d.note_editing {
        if hidden_lines {
            "Esc to finish · more lines".into()
        } else {
            "Esc to finish".into()
        }
    } else if !d.note.is_empty() {
        format!("{} / {NOTE_CAP}", d.note.len())
    } else {
        "Clears on lock".into()
    };

    let status_w = (inner_w - 116.0).max(0.0);
    if status_w >= 24.0 {
        scene.elements.push(elem(
            ElementId::NoteStatus,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad + 116.0, header_y + 2.0, status_w, 18.0),
            None,
            "Note status",
            false,
            ElementKind::Label {
                text: hint,
                font: Font::Caption,
                center: false,
                muted: false,
            },
        ));
    }

    scene.elements.push(elem(
        ElementId::NoteContent,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, surface_y, inner_w, surface_h),
        Some(Action::NoteEditFocus),
        action_accessible_name(Action::NoteEditFocus),
        true,
        ElementKind::NoteSurface {
            lines: display_lines,
            placeholder,
            editing: d.note_editing,
        },
    ));

    if input.pinned {
        scene.elements.push(elem(
            ElementId::Divider,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, divider_y, inner_w, 1.0),
            None,
            "",
            false,
            ElementKind::Divider,
        ));
        append_dock_and_context(&mut scene.elements, input, r, dock_y, Card::Note, false);
    }

    append_top_right_privacy_dots(&mut scene.elements, input.details, r);
    scene
}

#[cfg(feature = "assistant")]
pub(super) fn build_assistant_scene(
    _hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    a: &crate::assistant::AssistantView,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Assistant, None);
    scene.expanded_primary = true;
    let pad = shell_pad(input.skin, false);
    let w = clamp_width(388.0, input.skin, input.work_width_dip);
    let inner_w = (w - pad * 2.0).max(120.0);

    let (prompt_lines, _) = note_lines(
        &a.prompt,
        a.editing_prompt.then_some(a.caret),
        (inner_w - 24.0).max(40.0),
        measure,
    );
    let placeholder = a.prompt.is_empty() && !a.editing_prompt;
    let display_lines = if placeholder {
        vec!["Ask about screen or press Mic…".into()]
    } else {
        prompt_lines.into_iter().take(2).collect()
    };
    let prompt_h = 46.0;
    let header_y = 14.0;
    let prompt_y = 42.0;
    let btn_y = prompt_y + prompt_h + 8.0;
    let btn_h = 28.0;
    let mut cur_y = btn_y + btn_h + 8.0;

    let approval_lines = a
        .approval_summary
        .as_ref()
        .map(|summary| match a.target_coords {
            Some((x, y)) => format!("{summary} @ ({x}, {y})"),
            None => summary.clone(),
        });
    let answer_lines: Vec<String> = if approval_lines.is_none() && !a.answer.trim().is_empty() {
        note_lines(&a.answer, None, (inner_w - 8.0).max(60.0), measure)
            .0
            .into_iter()
            .take(2)
            .collect()
    } else {
        Vec::new()
    };

    if approval_lines.is_some() {
        cur_y += 20.0 + 32.0;
    } else if !answer_lines.is_empty() {
        cur_y += answer_lines.len() as f32 * 16.0 + 8.0;
    }

    let divider_y = cur_y;
    let dock_y = divider_y + 8.0;
    let h = dock_y + dock_extra_height(input, false).max(8.0);
    let primary = primary_surface(input.skin, w, h, false);
    scene.primary = primary;
    let r = primary.rect;

    scene.elements.push(elem(
        ElementId::AssistantHeader,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, header_y, 96.0, 22.0),
        None,
        "Assistant",
        false,
        ElementKind::Label {
            text: "Assistant".into(),
            font: Font::Title,
            center: false,
            muted: false,
        },
    ));

    let status_text = if let Some(msg) = input.status {
        msg.to_owned()
    } else if a.mic_active {
        "Listening · Esc cancel".to_owned()
    } else {
        a.status.clone()
    };
    let status_w = (inner_w - 102.0).max(0.0);
    if status_w >= 32.0 {
        scene.elements.push(elem(
            ElementId::AssistantStatus,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad + 102.0, header_y + 2.0, status_w, 18.0),
            None,
            "Assistant status",
            false,
            ElementKind::Label {
                text: status_text,
                font: Font::Caption,
                center: false,
                muted: true,
            },
        ));
    }

    scene.elements.push(elem(
        ElementId::AssistantPrompt,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, prompt_y, inner_w, prompt_h),
        Some(Action::AssistantPromptFocus),
        action_accessible_name(Action::AssistantPromptFocus),
        true,
        ElementKind::NoteSurface {
            lines: display_lines,
            placeholder,
            editing: a.editing_prompt,
        },
    ));

    let mic_w = 82.0;
    let scr_w = 108.0;
    let ask_w = (inner_w - mic_w - scr_w - 12.0).max(64.0);
    scene.elements.push(elem(
        ElementId::AssistantMic,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad, btn_y, mic_w, btn_h),
        Some(Action::AssistantMic),
        action_accessible_name(Action::AssistantMic),
        !a.busy,
        ElementKind::Button {
            label: if a.mic_active { "Stop mic" } else { "Mic" }.into(),
            icon: None,
            emphasis: if a.mic_active {
                ControlEmphasis::Accent
            } else {
                ControlEmphasis::Subtle
            },
            show_label: true,
        },
    ));
    scene.elements.push(elem(
        ElementId::AssistantScreen,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad + mic_w + 6.0, btn_y, scr_w, btn_h),
        Some(Action::AssistantToggleScreen),
        action_accessible_name(Action::AssistantToggleScreen),
        !a.busy,
        ElementKind::Button {
            label: if a.include_screen {
                "Screen: On"
            } else {
                "Screen: Off"
            }
            .into(),
            icon: None,
            emphasis: ControlEmphasis::Subtle,
            show_label: true,
        },
    ));
    let can_ask = !a.busy && (!a.prompt.trim().is_empty() || a.include_screen);
    scene.elements.push(elem(
        ElementId::AssistantSend,
        BubbleAssignment::Primary,
        FRect::new(r.x + pad + mic_w + 6.0 + scr_w + 6.0, btn_y, ask_w, btn_h),
        Some(Action::AssistantSend),
        action_accessible_name(Action::AssistantSend),
        can_ask,
        ElementKind::Button {
            label: if a.busy { "Working…" } else { "Ask" }.into(),
            icon: None,
            emphasis: if can_ask {
                ControlEmphasis::Prominent
            } else {
                ControlEmphasis::Disabled
            },
            show_label: true,
        },
    ));

    let extra_y = btn_y + btn_h + 8.0;
    if let Some(banner) = approval_lines {
        scene.elements.push(elem(
            ElementId::AssistantAnswer,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, extra_y, inner_w, 16.0),
            None,
            "Pending action approval",
            false,
            ElementKind::Label {
                text: banner,
                font: Font::Caption,
                center: false,
                muted: false,
            },
        ));
        let half_w = (inner_w - 8.0) * 0.5;
        let act_y = extra_y + 20.0;
        scene.elements.push(elem(
            ElementId::AssistantApprove,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, act_y, half_w, 28.0),
            Some(Action::AssistantApprove),
            action_accessible_name(Action::AssistantApprove),
            !a.busy,
            ElementKind::Button {
                label: "Approve".into(),
                icon: None,
                emphasis: ControlEmphasis::Accent,
                show_label: true,
            },
        ));
        scene.elements.push(elem(
            ElementId::AssistantDeny,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad + half_w + 8.0, act_y, half_w, 28.0),
            Some(Action::AssistantDeny),
            action_accessible_name(Action::AssistantDeny),
            !a.busy,
            ElementKind::Button {
                label: "Deny".into(),
                icon: None,
                emphasis: ControlEmphasis::Subtle,
                show_label: true,
            },
        ));
    } else if !answer_lines.is_empty() {
        scene.elements.push(elem(
            ElementId::AssistantAnswer,
            BubbleAssignment::Primary,
            FRect::new(
                r.x + pad,
                extra_y,
                inner_w,
                answer_lines.len() as f32 * 16.0 + 4.0,
            ),
            None,
            "Assistant response",
            false,
            ElementKind::Label {
                text: answer_lines.join("\n"),
                font: Font::Muted,
                center: false,
                muted: true,
            },
        ));
    }

    if input.pinned {
        scene.elements.push(elem(
            ElementId::Divider,
            BubbleAssignment::Primary,
            FRect::new(r.x + pad, divider_y, inner_w, 1.0),
            None,
            "",
            false,
            ElementKind::Divider,
        ));
        append_dock_and_context(
            &mut scene.elements,
            input,
            r,
            dock_y,
            Card::Assistant,
            false,
        );
    }
    append_top_right_privacy_dots(&mut scene.elements, input.details, r);
    scene
}

fn note_lines(
    text: &str,
    caret: Option<usize>,
    max_line_dip: f32,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> (Vec<String>, bool) {
    let mut source = String::with_capacity(text.len() + usize::from(caret.is_some()) * 3);
    let mut caret_pos = None;
    if let Some(c_idx) = caret {
        let clamped = c_idx.min(text.len());
        let split_at = text
            .char_indices()
            .map(|(i, _)| i)
            .find(|&i| i >= clamped)
            .unwrap_or(text.len());
        source.push_str(&text[..split_at]);
        caret_pos = Some(source.len());
        source.push('│');
        source.push_str(&text[split_at..]);
    } else {
        source.push_str(text);
    }

    let mut lines = Vec::new();
    let mut caret_row = 0usize;
    let mut offset = 0usize;
    for raw_para in source.split('\n') {
        let para_start = offset;
        let para_end = para_start + raw_para.len();
        offset = para_end + 1;

        if raw_para.is_empty() {
            if caret_pos.is_some_and(|p| p >= para_start && p <= para_end) {
                caret_row = lines.len();
            }
            lines.push(String::new());
            continue;
        }

        let mut rem_start = 0usize;
        while rem_start < raw_para.len() {
            let rem = &raw_para[rem_start..];
            let chunk_len = if sanitize_measure(measure(Font::NoteBody, rem).0) <= max_line_dip {
                rem.len()
            } else {
                let boundaries: Vec<usize> = rem.char_indices().map(|(i, _)| i).collect();
                let mut lo = 1usize;
                let mut hi = boundaries.len();
                let mut best = 1usize;
                while lo <= hi {
                    let mid = (lo + hi) / 2;
                    let byte_end = if mid == boundaries.len() {
                        rem.len()
                    } else {
                        boundaries[mid]
                    };
                    if sanitize_measure(measure(Font::NoteBody, &rem[..byte_end]).0) <= max_line_dip
                    {
                        best = mid;
                        lo = mid + 1;
                    } else {
                        hi = mid.saturating_sub(1);
                    }
                }
                let max_bytes = if best == boundaries.len() {
                    rem.len()
                } else {
                    boundaries[best]
                };
                if let Some(sp) = rem[..max_bytes].rfind(' ')
                    && sp > 0
                {
                    sp + 1
                } else {
                    max_bytes
                }
            };
            let abs_start = para_start + rem_start;
            let abs_end = abs_start + chunk_len;
            if caret_pos.is_some_and(|p| p >= abs_start && p < abs_end) {
                caret_row = lines.len();
            }
            lines.push(rem[..chunk_len].to_owned());
            rem_start += chunk_len;
        }
        if caret_pos.is_some_and(|p| p == para_end) {
            caret_row = lines.len().saturating_sub(1);
        }
    }

    let hidden = lines.len() > 3;
    (
        lines
            .into_iter()
            .skip(caret_row.saturating_sub(2))
            .take(3)
            .collect(),
        hidden,
    )
}

/// Compact transient system HUDs (`Volume`, `Brightness`, `Power`).
fn build_hud(
    input: &LayoutInput<'_>,
    kind: HudKind,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, None);
    let pad = shell_pad(input.skin, true);
    let h = 36.0;

    match kind {
        HudKind::Volume { percent, muted } => {
            let label = if muted {
                "Muted".to_owned()
            } else {
                format!("{percent}%")
            };
            let w = clamp_width(212.0, input.skin, input.work_width_dip);
            let primary = primary_surface(input.skin, w, h, true);
            scene.primary = primary;
            let r = primary.rect;
            scene.elements.push(elem(
                ElementId::HudIcon,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, 9.0, 18.0, 18.0),
                None,
                "Master output volume",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Volume {
                        muted,
                        level: percent,
                    },
                },
            ));
            let label_w = 40.0;
            let slider_x = r.x + pad + 24.0;
            let slider_w = (r.right() - pad - label_w - 6.0 - slider_x).max(16.0);
            scene.elements.push(elem(
                ElementId::HudSlider,
                BubbleAssignment::Primary,
                FRect::new(slider_x, 15.0, slider_w, 6.0),
                None,
                "Master output volume",
                false,
                ElementKind::Slider {
                    fill: u16::from(percent.min(100)) * 10,
                    accent: !muted,
                    thumb: false,
                },
            ));
            scene.elements.push(elem(
                ElementId::HudLabel,
                BubbleAssignment::Primary,
                FRect::new(r.right() - pad - label_w, 0.0, label_w, h),
                None,
                "Volume level",
                false,
                ElementKind::Label {
                    text: label,
                    font: Font::Caption,
                    center: false,
                    muted,
                },
            ));
        }
        HudKind::Brightness { percent } => {
            let label = format!("{percent}%");
            let w = clamp_width(212.0, input.skin, input.work_width_dip);
            let primary = primary_surface(input.skin, w, h, true);
            scene.primary = primary;
            let r = primary.rect;
            scene.elements.push(elem(
                ElementId::HudIcon,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, 9.0, 18.0, 18.0),
                None,
                "Display brightness",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Brightness,
                },
            ));
            let label_w = 36.0;
            let slider_x = r.x + pad + 24.0;
            let slider_w = (r.right() - pad - label_w - 6.0 - slider_x).max(16.0);
            scene.elements.push(elem(
                ElementId::HudSlider,
                BubbleAssignment::Primary,
                FRect::new(slider_x, 15.0, slider_w, 6.0),
                None,
                "Display brightness",
                false,
                ElementKind::Slider {
                    fill: u16::from(percent.min(100)) * 10,
                    accent: true,
                    thumb: false,
                },
            ));
            scene.elements.push(elem(
                ElementId::HudLabel,
                BubbleAssignment::Primary,
                FRect::new(r.right() - pad - label_w, 0.0, label_w, h),
                None,
                "Brightness level",
                false,
                ElementKind::Label {
                    text: label,
                    font: Font::Caption,
                    center: false,
                    muted: false,
                },
            ));
        }
        HudKind::Power {
            percent,
            charging,
            ac,
        } => {
            let is_charging = charging || ac;
            let label = match (percent, is_charging) {
                (Some(p), true) => format!("Charging {p}%"),
                (Some(p), false) => format!("Battery {p}%"),
                (None, true) => "On AC power".to_owned(),
                (None, false) => "Battery".to_owned(),
            };
            let text_w = sanitize_measure(measure(Font::Body, &label).0).max(80.0);
            let raw_w = pad * 2.0 + 18.0 + 8.0 + text_w;
            let w = clamp_width(raw_w, input.skin, input.work_width_dip);
            let primary = primary_surface(input.skin, w, h, true);
            scene.primary = primary;
            let r = primary.rect;
            scene.elements.push(elem(
                ElementId::HudIcon,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, 9.0, 18.0, 18.0),
                None,
                "Power status",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Power {
                        charging: is_charging,
                    },
                },
            ));
            scene.elements.push(elem(
                ElementId::HudLabel,
                BubbleAssignment::Primary,
                FRect::new(
                    r.x + pad + 26.0,
                    0.0,
                    (r.right() - pad - (r.x + pad + 26.0)).max(48.0),
                    h,
                ),
                None,
                "Power status",
                false,
                ElementKind::Label {
                    text: label,
                    font: Font::Body,
                    center: false,
                    muted: false,
                },
            ));
        }
        HudKind::ShelfDrop { count } => {
            return build_shelf_drop(input, count, measure);
        }
    }

    scene
}

/// Fold completion controls into a second row without replacing the playing track.
pub(super) fn music_completion(
    hysteresis: &mut LayoutHysteresis,
    input: &LayoutInput<'_>,
    media: &Media,
    completion: Completion,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut music = build_compact_music(hysteresis, input, media, measure);
    let alert = build_complete(input, completion, measure);
    let width = music.primary.rect.w.max(alert.primary.rect.w);
    let mut top = music.primary.rect;
    top.x = -width * 0.5;
    top.w = width;
    let height = top.h + alert.primary.rect.h + 8.0;
    music.primary = primary_surface(input.skin, width, height, false);
    music.completion_glow = alert.completion_glow;
    music.expanded_primary = true;
    music.elements.clear();
    populate_compact_music_elements(
        &mut music.elements,
        input,
        media,
        top,
        BubbleAssignment::Primary,
    );
    for item in &mut music.elements {
        item.bounds.y += 4.0;
    }

    let pad = shell_pad(input.skin, true);
    let alert_y = top.h + 4.0;
    let alert_h = alert.primary.rect.h;
    match completion {
        Completion::Alert(id) => {
            let done_w = 58.0;
            let ext_w = 64.0;
            let ext_x = top.right() - pad - ext_w;
            let done_x = ext_x - 6.0 - done_w;
            let text_x = top.x + pad + 24.0;
            let text_box_w = (done_x - 8.0 - text_x).max(24.0);

            music.elements.push(emerge_in_primary(
                elem(
                    ElementId::CompletionCheck,
                    BubbleAssignment::Primary,
                    FRect::new(top.x + pad, alert_y + (alert_h - 18.0) * 0.5, 18.0, 18.0),
                    None,
                    "Focus complete",
                    false,
                    ElementKind::Symbol {
                        symbol: Symbol::Check,
                    },
                ),
                ElementId::MediaTitle,
                width,
                height,
                0.0,
                height * 0.85,
            ));

            music.elements.push(emerge_in_primary(
                elem(
                    ElementId::CompletionLabel,
                    BubbleAssignment::Primary,
                    FRect::new(text_x, alert_y, text_box_w, alert_h),
                    None,
                    "Focus complete",
                    false,
                    ElementKind::Label {
                        text: "Focus complete".into(),
                        font: Font::Status,
                        center: false,
                        muted: false,
                    },
                ),
                ElementId::MediaTitle,
                width,
                height,
                0.0,
                height * 0.85,
            ));

            let done_action = Action::Timer(TimerAction::Done(id));
            music.elements.push(with_emergence(
                elem(
                    ElementId::FocusActionPrimary,
                    BubbleAssignment::Primary,
                    FRect::new(done_x, alert_y + 7.0, done_w, 30.0),
                    Some(done_action),
                    action_accessible_name(done_action),
                    true,
                    ElementKind::Button {
                        label: timer_caption(TimerAction::Done(id)).into(),
                        icon: None,
                        emphasis: ControlEmphasis::Accent,
                        show_label: true,
                    },
                ),
                ElementId::MediaPlayback,
                0.0,
                70.0,
            ));

            let ext_action = Action::Timer(TimerAction::Extend(id));
            music.elements.push(with_emergence(
                elem(
                    ElementId::FocusActionSecondary,
                    BubbleAssignment::Primary,
                    FRect::new(ext_x, alert_y + 7.0, ext_w, 30.0),
                    Some(ext_action),
                    action_accessible_name(ext_action),
                    true,
                    ElementKind::Button {
                        label: timer_caption(TimerAction::Extend(id)).into(),
                        icon: None,
                        emphasis: ControlEmphasis::Subtle,
                        show_label: true,
                    },
                ),
                ElementId::MediaPlayback,
                0.0,
                70.0,
            ));
        }
        Completion::Mark(id) => {
            let done_w = 52.0;
            music.elements.push(emerge_in_primary(
                elem(
                    ElementId::CompletionCheck,
                    BubbleAssignment::Primary,
                    FRect::new(top.x + pad, alert_y + (alert_h - 18.0) * 0.5, 18.0, 18.0),
                    None,
                    "Focus complete",
                    false,
                    ElementKind::Symbol {
                        symbol: Symbol::Check,
                    },
                ),
                ElementId::MediaTitle,
                width,
                height,
                0.0,
                height * 0.85,
            ));

            let done_action = Action::Timer(TimerAction::Done(id));
            music.elements.push(emerge_in_primary(
                elem(
                    ElementId::FocusActionPrimary,
                    BubbleAssignment::Primary,
                    FRect::new(top.right() - pad - done_w, alert_y + 4.0, done_w, 24.0),
                    Some(done_action),
                    action_accessible_name(done_action),
                    true,
                    ElementKind::Button {
                        label: timer_caption(TimerAction::Done(id)).into(),
                        icon: None,
                        emphasis: ControlEmphasis::Subtle,
                        show_label: true,
                    },
                ),
                ElementId::MediaPlayback,
                width,
                height,
                0.0,
                height * 0.85,
            ));
        }
    }
    music
}

/// State H: Activity completion (`Alert` with glow + Done/+5 min, or compact `Mark`).
fn build_complete(
    input: &LayoutInput<'_>,
    completion: Completion,
    measure: &mut dyn FnMut(Font, &str) -> (f32, f32),
) -> LiquidScene {
    let mut scene = base_scene(input, Card::Activity, None);
    let pad = shell_pad(input.skin, true);

    match completion {
        Completion::Alert(id) => {
            scene.completion_glow = true;
            scene.expanded_primary = true;
            let label = "Focus complete";
            let label_w = sanitize_measure(measure(Font::Status, label).0).max(86.0);
            let done_w = 58.0;
            let ext_w = 64.0;
            let h = 44.0;
            let raw_w = pad + 18.0 + 6.0 + label_w + 10.0 + done_w + 6.0 + ext_w + pad;
            let w = clamp_width(raw_w, input.skin, input.work_width_dip);
            let primary = primary_surface(input.skin, w, h, true);
            scene.primary = primary;
            let r = primary.rect;

            scene.elements.push(elem(
                ElementId::CompletionCheck,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, (h - 18.0) * 0.5, 18.0, 18.0),
                None,
                "Focus complete",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Check,
                },
            ));
            let ext_x = r.right() - pad - ext_w;
            let done_x = ext_x - 6.0 - done_w;
            let text_x = r.x + pad + 24.0;
            let text_box_w = (done_x - 8.0 - text_x).max(48.0);
            scene.elements.push(elem(
                ElementId::CompletionLabel,
                BubbleAssignment::Primary,
                FRect::new(text_x, 0.0, text_box_w, h),
                None,
                "Focus complete",
                false,
                ElementKind::Label {
                    text: label.into(),
                    font: Font::Status,
                    center: false,
                    muted: false,
                },
            ));

            let done_action = Action::Timer(TimerAction::Done(id));
            scene.elements.push(elem(
                ElementId::FocusActionPrimary,
                BubbleAssignment::Primary,
                FRect::new(done_x, 7.0, done_w, 30.0),
                Some(done_action),
                action_accessible_name(done_action),
                true,
                ElementKind::Button {
                    label: timer_caption(TimerAction::Done(id)).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Accent,
                    show_label: true,
                },
            ));

            let ext_action = Action::Timer(TimerAction::Extend(id));
            scene.elements.push(elem(
                ElementId::FocusActionSecondary,
                BubbleAssignment::Primary,
                FRect::new(ext_x, 7.0, ext_w, 30.0),
                Some(ext_action),
                action_accessible_name(ext_action),
                true,
                ElementKind::Button {
                    label: timer_caption(TimerAction::Extend(id)).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Subtle,
                    show_label: true,
                },
            ));
        }
        Completion::Mark(id) => {
            scene.completion_glow = false;
            scene.expanded_primary = false;
            let h = 32.0;
            let done_w = 52.0;
            let raw_w = pad + 18.0 + 6.0 + done_w + pad;
            let w = clamp_width(raw_w, input.skin, input.work_width_dip);
            let primary = primary_surface(input.skin, w, h, true);
            scene.primary = primary;
            let r = primary.rect;

            scene.elements.push(elem(
                ElementId::CompletionCheck,
                BubbleAssignment::Primary,
                FRect::new(r.x + pad, (h - 18.0) * 0.5, 18.0, 18.0),
                None,
                "Focus complete",
                false,
                ElementKind::Symbol {
                    symbol: Symbol::Check,
                },
            ));
            let done_action = Action::Timer(TimerAction::Done(id));
            scene.elements.push(elem(
                ElementId::FocusActionPrimary,
                BubbleAssignment::Primary,
                FRect::new(r.right() - pad - done_w, 4.0, done_w, 24.0),
                Some(done_action),
                action_accessible_name(done_action),
                true,
                ElementKind::Button {
                    label: timer_caption(TimerAction::Done(id)).into(),
                    icon: None,
                    emphasis: ControlEmphasis::Subtle,
                    show_label: true,
                },
            ));
        }
    }

    scene
}

#[cfg(test)]
mod tests {
    use super::super::super::panel::Artwork;
    use super::*;
    use inv_island::{
        AudioDevice, AudioStatus, CompletionId, MediaTimeline, PowerStatus, PrivacyStatus,
        ShelfItem, SystemStats,
    };
    use std::collections::HashSet;

    fn mono_measure(_font: Font, text: &str) -> (f32, f32) {
        (text.chars().count() as f32 * 8.0, 16.0)
    }

    fn default_audio() -> AudioStatus {
        AudioStatus {
            available: true,
            volume: 65,
            muted: false,
            devices: vec![
                AudioDevice {
                    id: "spk".into(),
                    name: "Speakers".into(),
                    active: true,
                },
                AudioDevice {
                    id: "hp".into(),
                    name: "Headphones".into(),
                    active: false,
                },
            ],
        }
    }

    fn default_details<'a>(audio: &'a AudioStatus, shelf: &'a [ShelfItem]) -> Details<'a> {
        Details {
            card: Card::Activity,
            privacy: PrivacyStatus::default(),
            timeline: None,
            power: PowerStatus::default(),
            audio,
            brightness: Some(80),
            stats: SystemStats {
                cpu_pct: 14,
                ram_pct: 48,
                ram_used_tenths_gb: 76,
                ram_total_tenths_gb: 160,
            },
            shelf,
            shelf_revision: 1,
            shelf_drag_over: false,
            note: "",
            note_editing: false,
            caret: 0,
            media_pulse: false,
        }
    }

    fn make_input<'a>(view: View<'a>, details: &'a Details<'a>, skin: &'a Skin) -> LayoutInput<'a> {
        LayoutInput {
            view,
            details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: None,
            clock_text: "09:30",
            skin,
            dpi: 96,
            work_width_dip: 1920.0,
            track_revision: 1,
            active_device: None,
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        }
    }

    fn sample_media(title: &str, artist: Option<&str>) -> Media {
        Media {
            title: title.into(),
            artist: artist.map(str::to_owned),
            playback: Playback::Playing,
            supported: vec![
                Transport::Previous,
                Transport::Play,
                Transport::Pause,
                Transport::Next,
            ],
        }
    }

    fn assert_scene_invariants(scene: &LiquidScene) {
        if !scene.visible {
            assert!(scene.elements.is_empty());
            return;
        }
        assert!(
            (scene.primary.rect.x + scene.primary.rect.w * 0.5).abs() < 0.01,
            "primary must be horizontally centered at x=0: {:?}",
            scene.primary.rect
        );
        assert_eq!(scene.primary.rect.y, 0.0);

        let mut seen = HashSet::new();
        let mut seen_actions = Vec::new();
        for el in &scene.elements {
            assert!(
                seen.insert(el.id),
                "duplicate ElementId {:?} in scene",
                el.id
            );
            if let Some(action) = el.action {
                assert!(
                    !seen_actions.contains(&action),
                    "duplicate Action {:?} on element {:?}",
                    action,
                    el.id
                );
                seen_actions.push(action);
            }
            let container = match el.bubble {
                BubbleAssignment::Primary => scene.primary.rect,
                BubbleAssignment::Secondary => {
                    scene
                        .secondary
                        .expect("Secondary element emitted without secondary surface")
                        .rect
                }
            };
            assert!(
                el.bounds.x >= container.x - 0.01
                    && el.bounds.y >= container.y - 0.01
                    && el.bounds.right() <= container.right() + 0.01
                    && el.bounds.bottom() <= container.bottom() + 0.01,
                "element {:?} bounds {:?} escape container {:?}",
                el.id,
                el.bounds,
                container
            );
            assert!(
                el.min_shell_width <= container.w + 0.01
                    && el.min_shell_height <= container.h + 0.01,
                "element {:?} emergence gate ({}, {}) exceeds container ({}, {})",
                el.id,
                el.min_shell_width,
                el.min_shell_height,
                container.w,
                container.h
            );
        }

        // Verify no two interactive controls in the same bubble overlap.
        let interactive: Vec<&LiquidElement> = scene
            .elements
            .iter()
            .filter(|e| e.action.is_some() || e.id == ElementId::ContextMenuTrigger)
            .collect();
        for (i, a) in interactive.iter().enumerate() {
            for b in &interactive[i + 1..] {
                if a.bubble != b.bubble {
                    continue;
                }
                let overlaps_x =
                    a.bounds.x < b.bounds.right() - 0.01 && b.bounds.x < a.bounds.right() - 0.01;
                let overlaps_y =
                    a.bounds.y < b.bounds.bottom() - 0.01 && b.bounds.y < a.bounds.bottom() - 0.01;
                assert!(
                    !(overlaps_x && overlaps_y),
                    "interactive elements {:?} ({:?}) and {:?} ({:?}) overlap",
                    a.id,
                    a.bounds,
                    b.id,
                    b.bounds
                );
            }
        }
    }

    #[test]
    fn hidden_view_returns_invisible_empty_scene() {
        let skin = Skin::default();
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let input = make_input(View::Hidden, &details, &skin);
        let mut hyst = LayoutHysteresis::default();
        let scene = build_scene(&mut hyst, &input, &mut mono_measure);
        assert!(!scene.visible);
        assert_scene_invariants(&scene);
    }

    #[test]
    fn dormant_capsule_stays_digit_invariant_and_expands_on_hover() {
        let skin = Skin::default();
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let mut hyst = LayoutHysteresis::default();

        let mut widths = Vec::new();
        for time in ["01:11", "09:30", "23:59"] {
            let mut input = make_input(View::Idle, &details, &skin);
            input.clock_text = time;
            // Deliberately measure variable-width digits to ensure layout measures "88:88".
            let scene = build_scene(&mut hyst, &input, &mut |_font, s| {
                let w: f32 = s.chars().map(|c| if c == '1' { 4.0 } else { 11.0 }).sum();
                (w, 16.0)
            });
            assert_scene_invariants(&scene);
            assert!(!scene.expanded_primary);
            assert!((86.0..=98.0).contains(&scene.primary.rect.w));
            assert!((26.0..=28.0).contains(&scene.primary.rect.h));
            assert!(
                scene
                    .elements
                    .iter()
                    .any(|e| e.id == ElementId::DormantMark)
            );
            assert!(
                scene
                    .elements
                    .iter()
                    .any(|e| e.id == ElementId::DormantTime)
            );
            assert!(
                !scene
                    .elements
                    .iter()
                    .any(|e| matches!(e.id, ElementId::DockButton(_)))
            );
            widths.push(scene.primary.rect.w);
        }
        assert_eq!(widths[0], widths[1]);
        assert_eq!(widths[1], widths[2]);

        let mut hover_input = make_input(View::Idle, &details, &skin);
        hover_input.hover_zone = HoverZone::Primary;
        let hovered = build_scene(&mut hyst, &hover_input, &mut mono_measure);
        assert_scene_invariants(&hovered);
        assert!(hovered.expanded_primary);
        assert!(
            hovered
                .elements
                .iter()
                .any(|e| e.id == ElementId::FocusIndicator)
        );
        assert!(
            hovered
                .elements
                .iter()
                .any(|e| e.id == ElementId::FocusStatus)
        );
        assert!(hovered.elements.iter().any(|e| {
            e.id == ElementId::FocusActionPrimary
                && e.action == Some(Action::Timer(TimerAction::Start))
        }));
    }

    #[test]
    fn compact_music_sizes_to_title_and_repositions_on_missing_artwork() {
        let skin = Skin::default();
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let art = Artwork::Placeholder;

        let short = sample_media("Hi", None);
        let long = sample_media("A Very Long Symphonic Electronic Track Title", None);

        let mut h_short = LayoutHysteresis::default();
        let mut in_short = make_input(View::Music(&short), &details, &skin);
        in_short.artwork = Some(&art);
        let s_short = build_scene(&mut h_short, &in_short, &mut mono_measure);

        let mut h_long = LayoutHysteresis::default();
        let mut in_long = make_input(View::Music(&long), &details, &skin);
        in_long.artwork = Some(&art);
        let s_long = build_scene(&mut h_long, &in_long, &mut mono_measure);

        assert_scene_invariants(&s_short);
        assert_scene_invariants(&s_long);
        assert!(s_short.primary.rect.w < s_long.primary.rect.w);
        assert!(s_long.primary.rect.w <= skin.geometry.maximum_width as f32);

        let mut h_no_art = LayoutHysteresis::default();
        let in_no_art = make_input(View::Music(&short), &details, &skin);
        let s_no_art = build_scene(&mut h_no_art, &in_no_art, &mut mono_measure);
        assert_scene_invariants(&s_no_art);
        assert!(
            !s_no_art
                .elements
                .iter()
                .any(|e| e.id == ElementId::MediaArtwork)
        );
        let title_with_art = s_short
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaTitle)
            .unwrap();
        let title_no_art = s_no_art
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaTitle)
            .unwrap();
        // Without artwork, the text shifts cleanly toward the left padding.
        assert!(
            (title_no_art.bounds.x - s_no_art.primary.rect.x)
                < (title_with_art.bounds.x - s_short.primary.rect.x)
        );
    }

    #[test]
    fn layout_hysteresis_absorbs_small_jitter_and_adapts_to_real_changes() {
        let skin = Skin::default();
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let mut hyst = LayoutHysteresis::default();

        let track1 = sample_media("Midnight", None);
        let input1 = make_input(View::Music(&track1), &details, &skin);
        let scene1 = build_scene(&mut hyst, &input1, &mut |_f, _| (100.0, 16.0));

        // +3.5 DIP (< 6.0 DIP threshold) should not twitch the shell width.
        let track2 = sample_media("Midnight!", None);
        let input2 = make_input(View::Music(&track2), &details, &skin);
        let scene2 = build_scene(&mut hyst, &input2, &mut |_f, _| (103.5, 16.0));
        assert_eq!(scene1.primary.rect.w, scene2.primary.rect.w);

        // +40 DIP (>= 6.0 DIP threshold) should update shell width.
        let track3 = sample_media("Midnight City Extended", None);
        let input3 = make_input(View::Music(&track3), &details, &skin);
        let scene3 = build_scene(&mut hyst, &input3, &mut |_f, _| (140.0, 16.0));
        assert!(scene3.primary.rect.w > scene2.primary.rect.w);
    }

    #[test]
    fn expanded_music_uses_persistent_ids_timeline_and_emergence_anchors() {
        let skin = Skin::default();
        let audio = default_audio();
        let mut details = default_details(&audio, &[]);
        details.timeline = Some(MediaTimeline {
            position_ms: 45_000,
            duration_ms: 180_000,
            seekable: true,
        });
        let media = sample_media("Echoes", Some("Artist Name"));
        let art = Artwork::Placeholder;
        let timer = Countdown {
            seconds: 900,
            total_seconds: 1500,
            paused: false,
        };
        let mut input = make_input(
            View::Expanded {
                media: Some(&media),
                focus: Some(timer),
                actions: &[TimerAction::Pause, TimerAction::Cancel],
            },
            &details,
            &skin,
        );
        input.artwork = Some(&art);
        input.pinned = true;

        let mut hyst = LayoutHysteresis::default();
        let scene = build_scene(&mut hyst, &input, &mut mono_measure);
        assert_scene_invariants(&scene);
        assert!(scene.expanded_primary);

        let art_el = scene
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaArtwork)
            .unwrap();
        assert_eq!(art_el.bounds.w, 52.0);
        assert_eq!(art_el.bounds.h, 52.0);

        let prev_el = scene
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaPrevious)
            .unwrap();
        assert_eq!(prev_el.anchor, Some(ElementId::MediaPlayback));
        assert!(prev_el.min_shell_width > 0.0 && prev_el.min_shell_height > 0.0);
        assert!(matches!(
            prev_el.kind,
            ElementKind::Transport {
                emphasis: ControlEmphasis::Borderless,
                ..
            }
        ));

        let play_el = scene
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaPlayback)
            .unwrap();
        assert!(matches!(
            play_el.kind,
            ElementKind::Transport {
                emphasis: ControlEmphasis::Prominent,
                ..
            }
        ));

        let artist_el = scene
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaArtist)
            .unwrap();
        assert_eq!(artist_el.anchor, Some(ElementId::MediaTitle));

        assert!(
            scene
                .elements
                .iter()
                .any(|e| e.id == ElementId::MediaProgress)
        );
        assert!(
            scene
                .elements
                .iter()
                .any(|e| e.id == ElementId::MediaElapsed)
        );
        assert!(
            scene
                .elements
                .iter()
                .any(|e| e.id == ElementId::MediaRemaining)
        );
        assert!(scene.elements.iter().any(|e| e.id == ElementId::Divider));
        assert!(
            scene
                .elements
                .iter()
                .any(|e| e.id == ElementId::FocusIndicator)
        );
    }

    #[test]
    fn split_music_and_focus_supports_independent_hover_and_merged_fallback() {
        let mut skin = Skin::default();
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let media = sample_media("Horizon", Some("Synth"));
        let timer = Countdown {
            seconds: 1200,
            total_seconds: 1500,
            paused: false,
        };
        let mut hyst = LayoutHysteresis::default();

        // Compact split
        let input_compact = make_input(View::MusicAndFocus(&media, timer), &details, &skin);
        let s_compact = build_scene(&mut hyst, &input_compact, &mut mono_measure);
        assert_scene_invariants(&s_compact);
        assert!(s_compact.split_active);
        assert!(!s_compact.expanded_primary);
        assert!(!s_compact.expanded_secondary);
        let sec_c = s_compact.secondary.expect("split mode has secondary");
        assert!(
            (sec_c.rect.x - s_compact.primary.rect.right() - skin.geometry.bubble_spacing as f32)
                .abs()
                < 0.01
        );

        // Hover primary only
        let mut input_p = make_input(View::MusicAndFocus(&media, timer), &details, &skin);
        input_p.hover_zone = HoverZone::Primary;
        let s_p = build_scene(&mut hyst, &input_p, &mut mono_measure);
        assert_scene_invariants(&s_p);
        assert!(s_p.expanded_primary);
        assert!(!s_p.expanded_secondary);
        let sec_p = s_p.secondary.unwrap();
        assert_eq!(sec_p.rect.h, 36.0);
        assert!(
            (sec_p.rect.x - s_p.primary.rect.right() - skin.geometry.bubble_spacing as f32).abs()
                < 0.01
        );

        // Hover secondary only
        let mut input_s = make_input(View::MusicAndFocus(&media, timer), &details, &skin);
        input_s.hover_zone = HoverZone::Secondary;
        let s_s = build_scene(&mut hyst, &input_s, &mut mono_measure);
        assert_scene_invariants(&s_s);
        assert!(!s_s.expanded_primary);
        assert!(s_s.expanded_secondary);
        assert_eq!(s_s.primary.rect.h, 36.0);
        assert!(s_s.secondary.unwrap().rect.h > 60.0);
        assert!(s_s.elements.iter().any(|e| {
            e.id == ElementId::FocusActionPrimary
                && e.bubble == BubbleAssignment::Secondary
                && e.action == Some(Action::Timer(TimerAction::Pause))
        }));
        assert!(s_s.elements.iter().any(|e| {
            e.id == ElementId::FocusActionSecondary
                && e.bubble == BubbleAssignment::Secondary
                && e.action == Some(Action::Timer(TimerAction::Cancel))
        }));

        // Split disabled -> single merged capsule
        skin.interaction.split_activities = false;
        let input_merged = make_input(View::MusicAndFocus(&media, timer), &details, &skin);
        let s_merged = build_scene(&mut hyst, &input_merged, &mut mono_measure);
        assert_scene_invariants(&s_merged);
        assert!(!s_merged.split_active);
        assert!(s_merged.secondary.is_none());
    }

    #[test]
    fn controls_card_hides_brightness_when_unsupported() {
        let skin = Skin::default();
        let audio = default_audio();
        let mut details = default_details(&audio, &[]);
        details.card = Card::Controls;
        details.brightness = None;

        let mut input = make_input(
            View::Expanded {
                media: None,
                focus: None,
                actions: &[TimerAction::Start],
            },
            &details,
            &skin,
        );
        input.pinned = true;

        let mut hyst = LayoutHysteresis::default();
        let scene_no_b = build_scene(&mut hyst, &input, &mut mono_measure);
        assert_scene_invariants(&scene_no_b);
        assert!(
            !scene_no_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlBrightness)
        );
        assert!(
            scene_no_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlVolume)
        );
        assert!(
            scene_no_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlMute)
        );
        assert!(
            scene_no_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlMixer)
        );
        assert!(
            scene_no_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlBluetooth)
        );
        assert!(
            scene_no_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlStats)
        );

        details.brightness = Some(72);
        let input_with_b = make_input(
            View::Expanded {
                media: None,
                focus: None,
                actions: &[TimerAction::Start],
            },
            &details,
            &skin,
        );
        let scene_with_b = build_scene(&mut hyst, &input_with_b, &mut mono_measure);
        assert_scene_invariants(&scene_with_b);
        assert!(
            scene_with_b
                .elements
                .iter()
                .any(|e| e.id == ElementId::ControlBrightness)
        );
    }

    #[test]
    fn shelf_card_and_drag_drop_states() {
        let skin = Skin::default();
        let audio = default_audio();
        let items = vec![
            ShelfItem {
                name: "report.pdf".into(),
                path: "C:\\report.pdf".into(),
                size_bytes: 2048,
                is_dir: false,
            },
            ShelfItem {
                name: "Assets".into(),
                path: "C:\\Assets".into(),
                size_bytes: 0,
                is_dir: true,
            },
        ];
        let mut details = default_details(&audio, &items);
        details.card = Card::Shelf;
        let mut hyst = LayoutHysteresis::default();

        let mut input = make_input(
            View::Expanded {
                media: None,
                focus: None,
                actions: &[],
            },
            &details,
            &skin,
        );
        input.pinned = true;
        let scene = build_scene(&mut hyst, &input, &mut mono_measure);
        assert_scene_invariants(&scene);
        assert!(!scene.drop_receptive);
        let chip0 = scene
            .elements
            .iter()
            .find(|e| e.id == ElementId::ShelfItem(0))
            .unwrap();
        assert!(matches!(
            &chip0.kind,
            ElementKind::ShelfChip { ext, size_label, is_dir: false, .. }
                if ext == "PDF" && size_label == "2 KB"
        ));
        let chip1 = scene
            .elements
            .iter()
            .find(|e| e.id == ElementId::ShelfItem(1))
            .unwrap();
        assert!(matches!(
            &chip1.kind,
            ElementKind::ShelfChip { ext, is_dir: true, .. } if ext == "DIR"
        ));

        details.shelf_drag_over = true;
        let drag_input = make_input(View::Idle, &details, &skin);
        let drag_scene = build_scene(&mut hyst, &drag_input, &mut mono_measure);
        assert_scene_invariants(&drag_scene);
        assert!(drag_scene.drop_receptive);
        assert!(
            drag_scene
                .elements
                .iter()
                .any(|e| e.id == ElementId::ShelfDropZone)
        );
    }

    #[test]
    fn note_card_hides_clipboard_actions_until_context_open() {
        let skin = Skin::default();
        let audio = default_audio();
        let mut details = default_details(&audio, &[]);
        details.card = Card::Note;
        details.note = "Buy coffee";
        let mut hyst = LayoutHysteresis::default();

        let mut input = make_input(
            View::Expanded {
                media: None,
                focus: None,
                actions: &[],
            },
            &details,
            &skin,
        );
        input.pinned = true;
        input.context_open = false;

        let closed = build_scene(&mut hyst, &input, &mut mono_measure);
        assert_scene_invariants(&closed);
        assert!(
            closed
                .elements
                .iter()
                .any(|e| e.id == ElementId::NoteContent && e.action == Some(Action::NoteEditFocus))
        );
        assert!(!closed.elements.iter().any(|e| matches!(
            e.id,
            ElementId::NotePaste
                | ElementId::NoteCopy
                | ElementId::NoteClear
                | ElementId::ContextHide
        )));

        input.context_open = true;
        let opened = build_scene(&mut hyst, &input, &mut mono_measure);
        assert_scene_invariants(&opened);
        assert!(
            opened
                .elements
                .iter()
                .any(|e| e.id == ElementId::NotePaste && e.action == Some(Action::NotePaste))
        );
        assert!(
            opened
                .elements
                .iter()
                .any(|e| e.id == ElementId::NoteCopy && e.action == Some(Action::NoteCopy))
        );
        assert!(
            opened
                .elements
                .iter()
                .any(|e| e.id == ElementId::NoteClear && e.action == Some(Action::NoteClear))
        );
        assert!(
            opened
                .elements
                .iter()
                .any(|e| e.id == ElementId::ContextHide && e.action == Some(Action::HideTen))
        );
    }

    #[test]
    fn completion_states_and_progressive_disclosure_dock() {
        let skin = Skin::default();
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let mut hyst = LayoutHysteresis::default();

        let alert = build_scene(
            &mut hyst,
            &make_input(
                View::Complete(Completion::Alert(CompletionId(1))),
                &details,
                &skin,
            ),
            &mut mono_measure,
        );
        assert_scene_invariants(&alert);
        assert!(alert.completion_glow);
        assert!(
            alert
                .elements
                .iter()
                .any(|e| e.id == ElementId::CompletionCheck)
        );
        assert!(
            alert
                .elements
                .iter()
                .any(|e| e.id == ElementId::CompletionLabel)
        );
        assert!(
            alert
                .elements
                .iter()
                .any(|e| e.id == ElementId::FocusActionPrimary)
        );
        assert!(
            alert
                .elements
                .iter()
                .any(|e| e.id == ElementId::FocusActionSecondary)
        );

        let mark = build_scene(
            &mut hyst,
            &make_input(
                View::Complete(Completion::Mark(CompletionId(1))),
                &details,
                &skin,
            ),
            &mut mono_measure,
        );
        assert_scene_invariants(&mark);
        assert!(
            mark.elements
                .iter()
                .any(|e| e.id == ElementId::CompletionCheck)
        );
        assert!(
            mark.elements
                .iter()
                .any(|e| e.id == ElementId::FocusActionPrimary)
        );

        // Verify pinned dock emits minimal icon buttons (show_label: false) + context trigger,
        // never old text-pill footer buttons.
        let mut pinned_in = make_input(
            View::Expanded {
                media: None,
                focus: None,
                actions: &[TimerAction::Start],
            },
            &details,
            &skin,
        );
        pinned_in.pinned = true;
        let pinned = build_scene(&mut hyst, &pinned_in, &mut mono_measure);
        assert_scene_invariants(&pinned);
        for i in 0..4u8 {
            let dock = pinned
                .elements
                .iter()
                .find(|e| e.id == ElementId::DockButton(i))
                .expect("dock button present");
            assert!(matches!(
                dock.kind,
                ElementKind::Button {
                    show_label: false,
                    ..
                }
            ));
        }
        assert!(
            pinned
                .elements
                .iter()
                .any(|e| e.id == ElementId::ContextMenuTrigger)
        );
        assert!(
            !pinned
                .elements
                .iter()
                .any(|e| e.id == ElementId::ContextHide)
        );
    }

    #[test]
    fn work_width_clamping_respects_skin_geometry_limits() {
        let mut skin = Skin::default();
        skin.geometry.minimum_width = 100;
        skin.geometry.maximum_width = 400;
        let audio = default_audio();
        let details = default_details(&audio, &[]);
        let media = sample_media(
            "An Extraordinarily Long Track Title That Would Exceed Monitor Width",
            None,
        );
        let mut hyst = LayoutHysteresis::default();

        let mut narrow_in = make_input(View::Music(&media), &details, &skin);
        narrow_in.work_width_dip = 300.0;
        let narrow = build_scene(&mut hyst, &narrow_in, &mut mono_measure);
        assert_scene_invariants(&narrow);
        assert!(narrow.primary.rect.w <= 300.0 - 32.0 + 0.01);

        let dormant_in = make_input(View::Idle, &details, &skin);
        let dormant = build_scene(&mut hyst, &dormant_in, &mut mono_measure);
        assert_scene_invariants(&dormant);
        assert!(dormant.primary.rect.w >= 100.0);
    }

    #[test]
    fn exhaustive_state_sweep_has_no_duplicate_ids_overlaps_or_blocked_emergence() {
        let mut narrow_skin = Skin::default();
        narrow_skin.geometry.maximum_width = 240;
        let mono_skin = Skin::parse(crate::skin::Preset::Monochrome.source()).unwrap();
        let default_skin = Skin::default();

        let audio = default_audio();
        let many_items: Vec<ShelfItem> = (0..SHELF_CAP)
            .map(|i| ShelfItem {
                name: format!("file_{i}.txt"),
                path: format!("C:\\tmp\\file_{i}.txt"),
                size_bytes: (i as u64 + 1) * 512,
                is_dir: i % 3 == 0,
            })
            .collect();
        let media = sample_media("Very Long Song Name Here", Some("Long Artist Name"));
        let art = Artwork::Placeholder;
        let timer = Countdown {
            seconds: 125,
            total_seconds: 1500,
            paused: true,
        };

        for skin in [&default_skin, &mono_skin, &narrow_skin] {
            let mut details = default_details(&audio, &many_items);
            details.privacy = PrivacyStatus {
                camera: true,
                mic: true,
            };
            details.timeline = Some(MediaTimeline {
                position_ms: 30_000,
                duration_ms: 210_000,
                seekable: true,
            });
            details.media_pulse = true;

            let mut hyst = LayoutHysteresis::default();
            for view in [
                View::Idle,
                View::Music(&media),
                View::Focus(timer),
                View::MusicAndFocus(&media, timer),
                View::Hud(HudKind::Volume {
                    percent: 42,
                    muted: false,
                }),
                View::Hud(HudKind::Brightness { percent: 90 }),
                View::Hud(HudKind::Power {
                    percent: Some(85),
                    charging: true,
                    ac: true,
                }),
                View::Hud(HudKind::ShelfDrop { count: 3 }),
                View::Complete(Completion::Alert(CompletionId(2))),
                View::Complete(Completion::Mark(CompletionId(2))),
            ] {
                for hover in [HoverZone::None, HoverZone::Primary, HoverZone::Secondary] {
                    let mut input = make_input(view, &details, skin);
                    input.hover_zone = hover;
                    input.artwork = Some(&art);
                    let scene = build_scene(&mut hyst, &input, &mut mono_measure);
                    assert_scene_invariants(&scene);
                }
            }

            for (shelf_slice, brightness) in [
                (&[][..], None),
                (&many_items[..1], Some(50)),
                (&many_items[..], Some(80)),
            ] {
                details.shelf = shelf_slice;
                details.brightness = brightness;
                for card in [Card::Activity, Card::Controls, Card::Shelf, Card::Note] {
                    details.card = card;
                    details.media_pulse = false;
                    details.note = "Line one\nLine two with extra text to wrap cleanly";
                    details.note_editing = true;
                    details.caret = 8;
                    for context_open in [false, true] {
                        let mut input = make_input(
                            View::Expanded {
                                media: Some(&media),
                                focus: Some(timer),
                                actions: &[TimerAction::Resume, TimerAction::Cancel],
                            },
                            &details,
                            skin,
                        );
                        input.pinned = true;
                        input.context_open = context_open;
                        input.artwork = Some(&art);
                        let scene = build_scene(&mut hyst, &input, &mut mono_measure);
                        assert_scene_invariants(&scene);
                    }
                }
            }
        }
    }

    #[test]
    fn wave3_layout_fixes_narrow_completion_controls_and_hysteresis() {
        let skin = Skin::default();
        let audio = default_audio();
        let mut details = default_details(&audio, &[]);
        details.privacy = PrivacyStatus {
            camera: true,
            mic: true,
        };
        details.timeline = Some(MediaTimeline {
            position_ms: 6_300_000,
            duration_ms: 12_600_000,
            seekable: true,
        });
        let media = sample_media("Night Signal", Some("Nova Vale"));
        let art = Artwork::Placeholder;
        let mut hyst = LayoutHysteresis::default();

        // Music completion keeps CompletionCheck + CompletionLabel + Accent Done + MediaTitle.
        let mut comp_in = make_input(View::Music(&media), &details, &skin);
        comp_in.artwork = Some(&art);
        let comp = music_completion(
            &mut hyst,
            &comp_in,
            &media,
            Completion::Alert(CompletionId(1)),
            &mut mono_measure,
        );
        assert_scene_invariants(&comp);
        assert!(comp.elements.iter().any(|e| e.id == ElementId::MediaTitle));
        let check = comp
            .elements
            .iter()
            .find(|e| e.id == ElementId::CompletionCheck)
            .expect("CompletionCheck preserved");
        let label = comp
            .elements
            .iter()
            .find(|e| e.id == ElementId::CompletionLabel)
            .expect("CompletionLabel preserved");
        assert!(check.bounds.right() <= label.bounds.x);
        let done = comp
            .elements
            .iter()
            .find(|e| e.id == ElementId::FocusActionPrimary)
            .unwrap();
        assert!(matches!(
            done.kind,
            ElementKind::Button {
                emphasis: ControlEmphasis::Accent,
                ..
            }
        ));
        assert!(
            !comp
                .elements
                .iter()
                .any(|e| e.id == ElementId::FocusIndicator)
        );

        // PulseMusic prevents PrivacyDot from touching MediaPlayback.
        details.media_pulse = true;
        let mut pulse_in = make_input(View::Music(&media), &details, &skin);
        pulse_in.artwork = Some(&art);
        let pulse = build_scene(&mut hyst, &pulse_in, &mut mono_measure);
        assert_scene_invariants(&pulse);
        let play = pulse
            .elements
            .iter()
            .find(|e| e.id == ElementId::MediaPlayback)
            .unwrap();
        let dot0 = pulse
            .elements
            .iter()
            .find(|e| e.id == ElementId::PrivacyDot(0))
            .unwrap();
        assert!(dot0.bounds.x >= play.bounds.right() + 4.0);

        // Narrow work_width_dip <= 682 across split / controls / shelf / expanded.
        details.media_pulse = false;
        let timer = Countdown {
            seconds: 1500,
            total_seconds: 1500,
            paused: false,
        };
        for hover in [HoverZone::None, HoverZone::Primary, HoverZone::Secondary] {
            let mut narrow_split = make_input(View::MusicAndFocus(&media, timer), &details, &skin);
            narrow_split.work_width_dip = 682.0;
            narrow_split.hover_zone = hover;
            narrow_split.artwork = Some(&art);
            let scene = build_scene(&mut hyst, &narrow_split, &mut mono_measure);
            assert_scene_invariants(&scene);
        }

        // Separate Title vs Body hysteresis fields.
        let merged_in = make_input(View::MusicAndFocus(&media, timer), &details, &skin);
        let _ =
            build_music_and_focus_merged(&mut hyst, &merged_in, &media, timer, &mut mono_measure);
        assert_eq!(hyst.last_body_title, "Night Signal");
        assert!(hyst.body_title_width_dip > 0.0);

        // build_focus reserves Paused width identically to Focus.
        let running_focus = build_scene(
            &mut hyst,
            &make_input(View::Focus(timer), &details, &skin),
            &mut mono_measure,
        );
        let paused_timer = Countdown {
            paused: true,
            ..timer
        };
        let paused_focus = build_scene(
            &mut hyst,
            &make_input(View::Focus(paused_timer), &details, &skin),
            &mut mono_measure,
        );
        assert_eq!(running_focus.primary.rect.w, paused_focus.primary.rect.w);
    }
}
