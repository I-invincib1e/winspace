//! Win32 window host, pointer/keyboard microinteractions, and UIA bridge for `--liquid`.
use std::cell::RefCell;
use std::io;

use inv_island::{Card, View};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::MONITORINFO;

use super::super::controller::Controller;
use super::super::geometry::primary_info;
use super::super::media::Key;
use super::super::paint;
use super::super::panel::{Action, Bounds, Button, Font};
use super::super::profile;
use super::layout::build_scene;
use super::material::{clear_caches, render_liquid_profiled};
use super::physics::PhysicsEngine;
use super::sdf::SdfShape;
use super::types::{
    BubbleAssignment, CanvasFrame, ElementId, ElementKind, HoverZone, LayoutHysteresis,
    LayoutInput, LiquidElement, LiquidScene, LiquidTheme, MotionSnapshot, PointerState,
    WallpaperBackdrop, dip_to_px, px_to_dip, windows_transparency_enabled,
};
use crate::skin::Skin;

const CANVAS_MARGIN_DIP: f32 = 20.0;
const CARDS: [Card; 4] = [Card::Activity, Card::Controls, Card::Shelf, Card::Note];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiquidHit {
    Disabled,
    Body(BubbleAssignment),
    Control(ElementId, Option<Action>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiquidRelease {
    None,
    Body(BubbleAssignment),
    Action(Action),
    ToggleContextMenu,
    CycleCard(Card),
}

pub fn next_card(current: Card, backwards: bool) -> Card {
    let pos = CARDS.iter().position(|&c| c == current).unwrap_or(0);
    CARDS[(pos + if backwards { CARDS.len() - 1 } else { 1 }) % CARDS.len()]
}

fn card_for_index(idx: u8) -> Card {
    CARDS[idx as usize % CARDS.len()]
}

fn is_interactive(el: &LiquidElement) -> bool {
    el.action.is_some() || matches!(el.id, ElementId::ContextMenuTrigger | ElementId::PageDot(_))
}

fn element_action(el: &LiquidElement) -> Option<Action> {
    if let Some(action) = el.action {
        return Some(action);
    }
    match el.id {
        ElementId::PageDot(idx) => Some(Action::Card(card_for_index(idx))),
        _ => None,
    }
}

fn monitor_info_or_default() -> MONITORINFO {
    primary_info().unwrap_or(MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        dwFlags: 0,
    })
}

/// Anchors Scene `(0, 0)` + `offset_x` to primary monitor top-center + `8 DIP`,
/// clamping the visible glass body inside `work` before expanding by `margin_dip`.
pub fn anchor_canvas(
    screen: RECT,
    work: RECT,
    shape: &SdfShape,
    margin_dip: f32,
    offset_x: i32,
    dpi: i32,
) -> CanvasFrame {
    let dpi = dpi.max(48);
    let body = shape.bounding_dip(0.0);
    let center_x_px = screen.left as f32 + (screen.right - screen.left) as f32 * 0.5;
    let desired_scene_x_px = center_x_px + dip_to_px(offset_x as f32, dpi);
    let desired_scene_y_px = screen.top as f32 + dip_to_px(8.0, dpi);

    // The union's fractional bounds change as the timer separates. Clamp the
    // scene anchor itself, then round only the outer window edges. Preserve the
    // fractional inset for painting, hit testing and UI Automation.
    let margin_px = dip_to_px(margin_dip.max(0.0), dpi);
    let axis = |desired: f32, start: f32, end: f32, work_start: i32, work_end: i32| {
        let start = dip_to_px(start, dpi);
        let end = dip_to_px(end, dpi);
        let min = work_start as f32 - start;
        let max = work_end as f32 - end;
        let anchor = desired.clamp(min, max.max(min));
        let first = (anchor + start - margin_px).floor();
        let last = (anchor + end + margin_px).ceil();
        (
            first as i32,
            (last - first).max(1.0) as i32,
            px_to_dip(first - anchor, dpi),
        )
    };
    let (screen_x, width_px, origin_x) = axis(
        desired_scene_x_px,
        body.x,
        body.right(),
        work.left,
        work.right,
    );
    let (screen_y, height_px, origin_y) = axis(
        desired_scene_y_px,
        body.y,
        body.bottom(),
        work.top,
        work.bottom,
    );

    CanvasFrame {
        dpi,
        margin_dip,
        origin_dip: [origin_x, origin_y],
        width_px,
        height_px,
        screen_pos: [screen_x, screen_y],
    }
}

#[inline]
fn pixel_to_scene(canvas: CanvasFrame, px: i32, py: i32) -> [f32; 2] {
    [
        canvas.origin_dip[0] + px_to_dip(px as f32 + 0.5, canvas.dpi),
        canvas.origin_dip[1] + px_to_dip(py as f32 + 0.5, canvas.dpi),
    ]
}

pub struct LiquidHost {
    pub hysteresis: LayoutHysteresis,
    pub physics: PhysicsEngine,
    pub pointer: PointerState,
    pub scene: Option<LiquidScene>,
    pub snapshot: Option<MotionSnapshot>,
    pub shape: Option<SdfShape>,
    pub canvas: Option<CanvasFrame>,
    pub context_open: bool,
    pub previous_clock_text: String,
    pub last_time_ms: f64,
    pub dpi: i32,
    last_key: Key,
    track_revision: u64,
    last_card: Card,
    reduced: bool,
    pointer_dirty: bool,
    pressed_hit: Option<LiquidHit>,
    pixel_scratch: RefCell<Vec<u32>>,
}

impl Default for LiquidHost {
    fn default() -> Self {
        Self::new(96)
    }
}

impl LiquidHost {
    pub fn new(dpi: i32) -> Self {
        Self {
            hysteresis: LayoutHysteresis::default(),
            physics: PhysicsEngine::new(),
            pointer: PointerState::default(),
            scene: None,
            snapshot: None,
            shape: None,
            canvas: None,
            context_open: false,
            previous_clock_text: String::new(),
            last_time_ms: 0.0,
            dpi: dpi.max(48),
            last_key: Key::default(),
            track_revision: 0,
            last_card: Card::Activity,
            reduced: false,
            pointer_dirty: false,
            pressed_hit: None,
            pixel_scratch: RefCell::new(Vec::new()),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.visible)
    }

    pub fn is_animating(&self) -> bool {
        !self.physics.is_settled()
    }

    pub fn set_focused(&mut self, focused: Option<ElementId>) {
        if self.pointer.focused != focused {
            self.pointer.focused = focused;
            self.pointer_dirty = true;
        }
    }

    pub fn focused_action(&self) -> Option<Action> {
        let fid = self.pointer.focused?;
        self.snapshot
            .as_ref()
            .and_then(|snap| {
                snap.elements
                    .iter()
                    .find(|a| a.element.id == fid && a.element.enabled && !a.retiring)
                    .map(|a| &a.element)
            })
            .or_else(|| {
                self.scene
                    .as_ref()?
                    .elements
                    .iter()
                    .find(|e| e.id == fid && e.enabled)
            })
            .and_then(element_action)
    }

    pub fn activate_focused(&mut self) -> Option<LiquidRelease> {
        let fid = self.pointer.focused?;
        if fid == ElementId::ContextMenuTrigger {
            self.context_open = !self.context_open;
            return Some(LiquidRelease::ToggleContextMenu);
        }
        let el = self
            .snapshot
            .as_ref()
            .and_then(|snap| {
                snap.elements
                    .iter()
                    .find(|a| a.element.id == fid && a.element.enabled && !a.retiring)
                    .map(|a| &a.element)
            })
            .or_else(|| {
                self.scene
                    .as_ref()?
                    .elements
                    .iter()
                    .find(|e| e.id == fid && e.enabled)
            })?;
        if let ElementId::PageDot(idx) = el.id {
            let active = self
                .scene
                .as_ref()
                .map_or(Card::Activity, |s| s.active_card);
            let card = match el.action {
                Some(Action::Card(c)) => c,
                _ => card_for_index(idx),
            };
            let target = if card == active {
                next_card(active, false)
            } else {
                card
            };
            return Some(LiquidRelease::CycleCard(target));
        }
        element_action(el).map(LiquidRelease::Action)
    }

    pub fn close_context_menu(&mut self) -> bool {
        if self.context_open {
            self.context_open = false;
            if self.pointer.focused.is_some() {
                self.pointer.focused = Some(ElementId::ContextMenuTrigger);
                self.pointer_dirty = true;
            }
            true
        } else {
            false
        }
    }

    pub fn sync_pointer(&mut self, skin: &Skin, reduced: bool, now_ms: f64) {
        self.reduced = reduced;
        self.last_time_ms = now_ms;
        if self.scene.is_some() {
            self.physics
                .sync_pointer_only(self.pointer, skin, reduced, now_ms);
            self.pointer_dirty = false;
            let info = monitor_info_or_default();
            self.refresh_snapshot_with_info(skin, info);
        }
    }

    pub fn sync_from_controller(
        &mut self,
        controller: &Controller,
        clock_text: &str,
        reduced: bool,
        now_ms: f64,
        dpi: i32,
    ) -> bool {
        let dpi = dpi.max(48);
        let prev_dpi = self.dpi;
        self.dpi = dpi;
        self.reduced = reduced;
        self.last_time_ms = now_ms;
        if !clock_text.is_empty() {
            self.previous_clock_text.clear();
            self.previous_clock_text.push_str(clock_text);
        }
        if controller.key != self.last_key {
            self.last_key = controller.key;
            self.track_revision = self
                .track_revision
                .wrapping_add(1)
                .max(controller.key.revision);
        }

        let view = controller.model.view();
        let details = controller.model.details();
        if !matches!(view, View::Expanded { .. }) || details.card != self.last_card {
            self.context_open = false;
        }
        self.last_card = details.card;

        let skin = &controller.appearance.skin;
        let info = monitor_info_or_default();
        let work_width_dip = px_to_dip((info.rcWork.right - info.rcWork.left).max(1) as f32, dpi);
        let effective_clock = if clock_text.is_empty() {
            self.previous_clock_text.as_str()
        } else {
            clock_text
        };
        let pulse_phase = details.media_pulse.then(|| {
            if reduced || skin.motion(reduced).is_zero() {
                0
            } else {
                ((now_ms.max(0.0) / 64.0) as u64) as u8
            }
        });

        // The model owns dwell and leave deadlines. A raw hit can light up
        // the glass immediately, but must not open a card early. Preserve the
        // expanded bubble through the transparent gap until leave commits.
        let hover_zone = match (view, self.pointer.hover_zone) {
            (View::Expanded { .. }, HoverZone::None) => match &self.scene {
                Some(s) if s.expanded_secondary => HoverZone::Secondary,
                Some(s) if s.expanded_primary => HoverZone::Primary,
                _ => HoverZone::None,
            },
            (View::Expanded { .. }, zone) => zone,
            _ => HoverZone::None,
        };
        let input = LayoutInput {
            view,
            details: &details,
            pinned: controller.model.pinned(),
            hover_zone,
            artwork: controller.artwork(),
            clock_text: effective_clock,
            skin,
            dpi,
            work_width_dip,
            track_revision: self.track_revision,
            active_device: controller.active_device(),
            settings_failed: controller.settings_failed(),
            status: controller.status_msg(),
            context_open: self.context_open,
            media_pulse_phase: pulse_phase,
        };

        let mut measure = |font: Font, text: &str| -> (f32, f32) {
            let (w_px, h_px) = paint::measure_text_px(dpi, font, text);
            (px_to_dip(w_px as f32, dpi), px_to_dip(h_px as f32, dpi))
        };
        let scene = if let View::Complete(completion) = view
            && skin.interaction.split_activities
            && !input.pinned
            && let Some(media) = controller.model.completion_media()
        {
            super::layout::music_completion(
                &mut self.hysteresis,
                &input,
                media,
                completion,
                &mut measure,
            )
        } else {
            #[cfg(feature = "assistant")]
            if matches!(view, View::Expanded { .. }) && input.details.card == Card::Assistant {
                super::layout::build_assistant_scene(
                    &mut self.hysteresis,
                    &input,
                    &controller.assistant_view,
                    &mut measure,
                )
            } else {
                build_scene(&mut self.hysteresis, &input, &mut measure)
            }
            #[cfg(not(feature = "assistant"))]
            {
                build_scene(&mut self.hysteresis, &input, &mut measure)
            }
        };

        if let Some(LiquidHit::Control(id, old_action)) = self.pressed_hit {
            let valid = scene
                .elements
                .iter()
                .any(|e| e.id == id && e.enabled && is_interactive(e) && e.action == old_action);
            if !valid {
                self.pressed_hit = None;
                self.pointer.pressed = None;
            }
        }
        if let Some(fid) = self.pointer.focused
            && !scene
                .elements
                .iter()
                .any(|e| e.id == fid && e.enabled && is_interactive(e))
        {
            self.pointer.focused = if !scene.visible {
                None
            } else {
                let is_valid = |id: ElementId| {
                    scene
                        .elements
                        .iter()
                        .any(|e| e.id == id && e.enabled && is_interactive(e))
                };
                if fid == ElementId::NoteClear {
                    [ElementId::NoteContent, ElementId::NotePaste]
                        .into_iter()
                        .find(|&id| is_valid(id))
                } else if matches!(
                    fid,
                    ElementId::ShelfRemove(_) | ElementId::ShelfClear | ElementId::ShelfPaste
                ) {
                    [ElementId::ShelfPaste, ElementId::ShelfClear]
                        .into_iter()
                        .find(|&id| is_valid(id))
                } else {
                    None
                }
                .or_else(|| {
                    scene
                        .elements
                        .iter()
                        .find(|e| e.enabled && is_interactive(e))
                        .map(|e| e.id)
                })
            };
        }

        let initial_boot = self.snapshot.is_none();
        let scene_changed = prev_dpi != dpi || self.scene.as_ref() != Some(&scene);
        self.scene = Some(scene);
        if let Some(scene) = &self.scene {
            self.physics
                .sync(scene, self.pointer, skin, reduced || initial_boot, now_ms);
        }
        self.pointer_dirty = false;
        self.refresh_snapshot_with_info(skin, info);
        scene_changed
    }

    pub fn step_frame(&mut self, skin: &Skin, reduced: bool, now_ms: f64, dpi: i32) -> bool {
        let dpi = dpi.max(48);
        self.dpi = dpi;
        self.reduced = reduced;
        self.last_time_ms = now_ms;
        if self.scene.is_some() {
            self.physics
                .sync_pointer_only(self.pointer, skin, reduced, now_ms);
            self.pointer_dirty = false;
            let info = monitor_info_or_default();
            self.refresh_snapshot_with_info(skin, info);
        }
        self.is_visible()
    }

    fn refresh_snapshot_with_info(&mut self, skin: &Skin, info: MONITORINFO) {
        if let Some(snap) = self.snapshot.as_mut() {
            self.physics.snapshot_into(snap);
        } else {
            self.snapshot = Some(self.physics.snapshot());
        }
        let visible = self.snapshot.as_ref().is_some_and(|s| s.visible);
        if !visible {
            self.shape = None;
            self.canvas = None;
            return;
        }
        let snap = self.snapshot.as_ref().unwrap();
        let shape = SdfShape::from_snapshot(snap, skin);
        let canvas = anchor_canvas(
            info.rcMonitor,
            info.rcWork,
            &shape,
            CANVAS_MARGIN_DIP,
            skin.offset_x,
            self.dpi,
        );
        self.shape = Some(shape);
        self.canvas = Some(canvas);
    }

    pub fn draw(
        &self,
        hwnd: HWND,
        skin: &Skin,
        mut probe: Option<&mut profile::Probe>,
    ) -> io::Result<()> {
        let (Some(snap), Some(shape), Some(canvas)) = (&self.snapshot, &self.shape, self.canvas)
        else {
            return Ok(());
        };
        if !snap.visible || canvas.width_px <= 0 || canvas.height_px <= 0 {
            return Ok(());
        }
        let theme = LiquidTheme::resolve(skin, windows_transparency_enabled());
        if let Some(p) = probe.as_deref_mut() {
            p.dpi = canvas.dpi;
            p.width_px = canvas.width_px;
            p.height_px = canvas.height_px;
            p.animating = u8::from(!self.physics.is_settled());
            p.outgoing = u8::from(snap.elements.iter().any(|e| e.retiring));
            p.solid = u8::from(theme.opaque_fallback);
            p.has_cover = u8::from(matches!(
                snap.current_artwork,
                Some(super::super::panel::Artwork::Cover(_))
            ));
        }

        let t_raster = probe.is_some().then(std::time::Instant::now);
        let count = canvas.width_px as usize * canvas.height_px as usize;
        let mut pixels = self.pixel_scratch.borrow_mut();
        pixels.resize(count, 0);
        render_liquid_profiled(
            &mut pixels,
            canvas,
            snap,
            shape,
            self.pointer,
            &theme,
            skin,
            WallpaperBackdrop::Transparent,
            probe.as_deref_mut(),
        )?;
        if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_raster) {
            p.raster_us += t0.elapsed().as_micros() as u64;
        }
        paint::submit_pixels(
            hwnd,
            canvas.screen_point(),
            canvas.width_px,
            canvas.height_px,
            255,
            &pixels,
            probe,
        )
    }

    pub fn point_on_surface(&self, px: i32, py: i32) -> bool {
        let (Some(snap), Some(shape), Some(canvas)) = (&self.snapshot, &self.shape, self.canvas)
        else {
            return false;
        };
        if !snap.visible || px < 0 || py < 0 || px >= canvas.width_px || py >= canvas.height_px {
            return false;
        }
        let [x_dip, y_dip] = pixel_to_scene(canvas, px, py);
        shape.hit_surface(x_dip, y_dip).is_some()
    }

    pub fn hit_test(&self, px: i32, py: i32) -> LiquidHit {
        let (Some(snap), Some(shape), Some(canvas)) = (&self.snapshot, &self.shape, self.canvas)
        else {
            return LiquidHit::Disabled;
        };
        if !snap.visible || px < 0 || py < 0 || px >= canvas.width_px || py >= canvas.height_px {
            return LiquidHit::Disabled;
        }
        let [x_dip, y_dip] = pixel_to_scene(canvas, px, py);
        let Some(bubble) = shape.hit_surface(x_dip, y_dip) else {
            return LiquidHit::Disabled;
        };
        for anim in snap.elements.iter().rev() {
            // An action transferring between bubbles can still be on its source
            // surface. Its animated bounds and the actual glass determine hits.
            if anim.opacity <= 0.25 || anim.retiring || !is_interactive(&anim.element) {
                continue;
            }
            if anim.bounds.contains(x_dip, y_dip) {
                return if anim.element.enabled {
                    LiquidHit::Control(anim.element.id, anim.element.action)
                } else {
                    LiquidHit::Disabled
                };
            }
        }
        LiquidHit::Body(bubble)
    }

    /// Updates `self.pointer` from client coordinates without triggering physics or layout sync.
    /// Returns `(needs_redraw, zone_changed)`.
    pub fn stage_pointer(&mut self, px: i32, py: i32, inside: bool, skin: &Skin) -> (bool, bool) {
        let prev = self.pointer;
        if !inside {
            self.pointer.inside_canvas = false;
            self.pointer.proximity = 0.0;
            self.pointer.hover_zone = HoverZone::None;
            self.pointer.hot = None;
            self.pointer.pressed = None;
            self.pressed_hit = None;
        } else {
            self.pointer.inside_canvas = true;
            if let (Some(shape), Some(canvas)) = (&self.shape, self.canvas) {
                let [x_dip, y_dip] = pixel_to_scene(canvas, px, py);
                self.pointer.scene_pos = [x_dip, y_dip];
                let sample = shape.eval(x_dip, y_dip);
                let margin = canvas.margin_dip.max(1.0);
                let falloff = (1.0 - sample.distance.max(0.0) / margin).clamp(0.0, 1.0);
                self.pointer.proximity =
                    falloff * skin.interaction.proximity_response.clamp(0.0, 1.0);
                self.pointer.hover_zone = match shape.hit_surface(x_dip, y_dip) {
                    Some(BubbleAssignment::Primary) => HoverZone::Primary,
                    Some(BubbleAssignment::Secondary) => HoverZone::Secondary,
                    None => HoverZone::None,
                };
            } else {
                self.pointer.proximity = 0.0;
                self.pointer.hover_zone = HoverZone::None;
            }
            self.pointer.hot = match self.hit_test(px, py) {
                LiquidHit::Control(id, _) => Some(id),
                _ => None,
            };
        }

        let zone_changed = self.pointer.hover_zone != prev.hover_zone;
        let state_changed = self.pointer.inside_canvas != prev.inside_canvas
            || zone_changed
            || self.pointer.hot != prev.hot;
        let proximity_changed = (self.pointer.proximity - prev.proximity).abs() > 0.01;
        let pos_moved = self.pointer.inside_canvas
            && ((self.pointer.scene_pos[0] - prev.scene_pos[0]).abs() > 0.5
                || (self.pointer.scene_pos[1] - prev.scene_pos[1]).abs() > 0.5)
            && (self.pointer.proximity > 0.01 || self.pointer.hover_zone != HoverZone::None);

        let needs_redraw = state_changed || proximity_changed || pos_moved;
        if needs_redraw {
            self.pointer_dirty = true;
        }
        (needs_redraw, zone_changed)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn update_pointer(&mut self, px: i32, py: i32, inside: bool, skin: &Skin) -> bool {
        let (needs_redraw, _) = self.stage_pointer(px, py, inside, skin);
        if needs_redraw && self.scene.is_some() {
            self.physics
                .sync_pointer_only(self.pointer, skin, self.reduced, self.last_time_ms);
            self.pointer_dirty = false;
            let info = monitor_info_or_default();
            self.refresh_snapshot_with_info(skin, info);
        }
        needs_redraw
    }

    pub fn press(&mut self, px: i32, py: i32) -> Option<LiquidHit> {
        let hit = self.hit_test(px, py);
        match hit {
            LiquidHit::Disabled => {
                self.pressed_hit = None;
                if self.pointer.pressed.take().is_some() {
                    self.pointer_dirty = true;
                }
                None
            }
            LiquidHit::Body(_) => {
                self.pressed_hit = Some(hit);
                if self.pointer.pressed.take().is_some() {
                    self.pointer_dirty = true;
                }
                Some(hit)
            }
            LiquidHit::Control(id, _) => {
                self.pressed_hit = Some(hit);
                self.pointer.hot = Some(id);
                if self.pointer.pressed != Some(id) {
                    self.pointer.pressed = Some(id);
                    self.pointer_dirty = true;
                }
                Some(hit)
            }
        }
    }

    pub fn release(&mut self, px: i32, py: i32) -> LiquidRelease {
        let pressed = self.pressed_hit.take();
        if self.pointer.pressed.take().is_some() {
            self.pointer_dirty = true;
        }
        let hit = self.hit_test(px, py);
        self.pointer.hot = match hit {
            LiquidHit::Control(id, _) => Some(id),
            _ => None,
        };
        let Some(pressed_hit) = pressed else {
            return LiquidRelease::None;
        };
        if pressed_hit != hit {
            return LiquidRelease::None;
        }
        match hit {
            LiquidHit::Disabled => LiquidRelease::None,
            LiquidHit::Body(bubble) => LiquidRelease::Body(bubble),
            LiquidHit::Control(ElementId::ContextMenuTrigger, _) => {
                self.context_open = !self.context_open;
                LiquidRelease::ToggleContextMenu
            }
            LiquidHit::Control(ElementId::PageDot(idx), action) => {
                let active = self
                    .scene
                    .as_ref()
                    .map_or(Card::Activity, |s| s.active_card);
                let dot_count = self.snapshot.as_ref().map_or(0, |snap| {
                    snap.elements
                        .iter()
                        .filter(|a| {
                            a.opacity > 0.25
                                && !a.retiring
                                && matches!(a.element.id, ElementId::PageDot(_))
                        })
                        .count()
                });
                let target = if let Some(Action::Card(card)) = action {
                    if dot_count <= 1 && card == active {
                        next_card(active, false)
                    } else {
                        card
                    }
                } else if dot_count <= 1 {
                    next_card(active, false)
                } else {
                    card_for_index(idx)
                };
                LiquidRelease::CycleCard(target)
            }
            LiquidHit::Control(_, Some(action)) => LiquidRelease::Action(action),
            LiquidHit::Control(_, None) => LiquidRelease::None,
        }
    }

    pub fn uia_buttons(&self) -> Vec<(Button, RECT)> {
        let (Some(snap), Some(canvas)) = (&self.snapshot, self.canvas) else {
            return Vec::new();
        };
        if !snap.visible {
            return Vec::new();
        }
        let mut out = Vec::new();
        for anim in &snap.elements {
            if anim.opacity <= 0.25 || anim.retiring {
                continue;
            }
            let Some(action) = element_action(&anim.element) else {
                continue;
            };
            if self.shape.as_ref().is_none_or(|shape| {
                shape
                    .hit_surface(anim.bounds.cx(), anim.bounds.cy())
                    .is_none()
            }) {
                continue;
            }
            let rect =
                anim.bounds
                    .to_px_rect(canvas.origin_dip[0], canvas.origin_dip[1], canvas.dpi);
            let clipped = RECT {
                left: rect.left.max(0),
                top: rect.top.max(0),
                right: rect.right.min(canvas.width_px),
                bottom: rect.bottom.min(canvas.height_px),
            };
            if clipped.left >= clipped.right || clipped.top >= clipped.bottom {
                continue;
            }
            let button = Button {
                bounds: Bounds(
                    anim.bounds.x.round() as i32,
                    anim.bounds.y.round() as i32,
                    anim.bounds.w.round() as i32,
                    anim.bounds.h.round() as i32,
                ),
                action,
                enabled: anim.element.enabled,
            };
            out.push((button, clipped));
        }
        out
    }

    pub fn uia_name(&self) -> String {
        let Some(snap) = &self.snapshot else {
            return String::from("INV Island");
        };
        if snap.elements.iter().any(|a| {
            a.opacity > 0.25
                && !a.retiring
                && matches!(
                    a.element.action,
                    Some(Action::Timer(inv_island::TimerAction::Done(_)))
                )
        }) {
            return String::from("INV Island, Focus complete");
        }
        let mut name = String::from("INV Island");
        for anim in &snap.elements {
            if anim.opacity <= 0.25 || anim.retiring {
                continue;
            }
            if let ElementKind::Label { text, font, .. } = &anim.element.kind
                && !text.is_empty()
                && *font != Font::NoteBody
            {
                name.push_str(", ");
                name.push_str(text);
            }
        }
        name
    }

    pub fn uia_focus_index(&self, buttons: &[(Button, RECT)]) -> Option<usize> {
        let action = self.focused_action()?;
        buttons
            .iter()
            .position(|(b, _)| b.enabled && b.action == action)
    }

    pub fn tab_elements(&self, current: Option<ElementId>, backwards: bool) -> Option<ElementId> {
        let snap = self.snapshot.as_ref()?;
        if !snap.visible {
            return None;
        }
        let mut ids: Vec<ElementId> = snap
            .elements
            .iter()
            .filter(|anim| {
                anim.opacity > 0.25
                    && !anim.retiring
                    && anim.element.enabled
                    && is_interactive(&anim.element)
            })
            .map(|anim| anim.element.id)
            .collect();
        if ids.is_empty()
            && let Some(scene) = &self.scene
            && scene.visible
        {
            ids.extend(
                scene
                    .elements
                    .iter()
                    .filter(|e| e.enabled && is_interactive(e))
                    .map(|e| e.id),
            );
        }
        let count = ids.len();
        if count == 0 {
            return None;
        }
        let pos = current.and_then(|id| ids.iter().position(|&eid| eid == id));
        let next_idx = match (pos, backwards) {
            (Some(i), true) => (i + count - 1) % count,
            (Some(i), false) => (i + 1) % count,
            (None, true) => count - 1,
            (None, false) => 0,
        };
        Some(ids[next_idx])
    }

    pub fn element_for_action(&self, action: Action) -> Option<ElementId> {
        self.snapshot
            .as_ref()
            .and_then(|snap| {
                snap.elements
                    .iter()
                    .find(|anim| {
                        anim.opacity > 0.25
                            && !anim.retiring
                            && anim.element.enabled
                            && element_action(&anim.element) == Some(action)
                    })
                    .map(|anim| anim.element.id)
            })
            .or_else(|| {
                self.scene
                    .as_ref()?
                    .elements
                    .iter()
                    .find(|e| e.enabled && element_action(e) == Some(action))
                    .map(|e| e.id)
            })
    }

    pub fn clear(&mut self) {
        clear_caches();
        self.hysteresis = LayoutHysteresis::default();
        self.physics.reset();
        self.pointer = PointerState::default();
        self.scene = None;
        self.snapshot = None;
        self.shape = None;
        self.canvas = None;
        self.context_open = false;
        self.pointer_dirty = false;
        self.pressed_hit = None;
        let mut buf = self.pixel_scratch.borrow_mut();
        buf.clear();
        buf.shrink_to_fit();
    }
}
