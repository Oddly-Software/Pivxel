//! Live 2.5D Sprite Stack Preview floating panel.
//! Renders the active frame's visible layers as rotated Z-slices, updating
//! automatically as you paint. Drag inside the preview to spin the turntable.

use std::time::{Duration, Instant};

use crate::canvas::stack::{render_stack, StackImage, StackOptions, MAX_STACK_STEP};
use crate::canvas::{RgbaColor, SharedStudioState};

use super::font::GLYPH_H;
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

const PANEL_W: i32 = 136;
const PANEL_H: i32 = 164;
const MARGIN: i32 = 6;
/// Turntable auto-rotation speed in degrees per second.
const SPIN_DEG_PER_SEC: f32 = 60.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct StackCacheKey {
    revision: u64,
    frame: usize,
    angle_bits: u32,
    step: u32,
    depth_shade: bool,
    rotsprite: bool,
}

#[derive(Clone, Debug)]
pub struct StackPreviewState {
    pub open: bool,
    pub angle_deg: f32,
    pub step: u32,
    pub depth_shade: bool,
    pub rotsprite: bool,
    pub spinning: bool,
    /// `0` = auto-fit; `1..=4` = fixed integer zoom.
    pub zoom: u32,
    dragging: bool,
    drag_start_x: i32,
    drag_start_angle: f32,
    last_spin_tick: Option<Instant>,
    cache_key: Option<StackCacheKey>,
    cache_img: Option<StackImage>,
}

impl Default for StackPreviewState {
    fn default() -> Self {
        Self {
            open: false,
            angle_deg: 35.0,
            step: 1,
            depth_shade: true,
            rotsprite: false,
            spinning: false,
            zoom: 0,
            dragging: false,
            drag_start_x: 0,
            drag_start_angle: 0.0,
            last_spin_tick: None,
            cache_key: None,
            cache_img: None,
        }
    }
}

impl StackPreviewState {
    pub fn options(&self) -> StackOptions {
        StackOptions {
            angle_deg: self.angle_deg,
            step: self.step,
            depth_shade: self.depth_shade,
            rotsprite: self.rotsprite,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        if !self.open {
            self.dragging = false;
            self.last_spin_tick = None;
        } else if self.spinning {
            self.last_spin_tick = Some(Instant::now());
        }
    }

    pub fn set_spinning(&mut self, spinning: bool) {
        self.spinning = spinning;
        self.last_spin_tick = if spinning { Some(Instant::now()) } else { None };
    }

    /// Advance turntable auto-spin; returns the next repaint interval while spinning.
    pub fn advance_spin(&mut self) -> Option<Duration> {
        if !self.open || !self.spinning || self.dragging {
            self.last_spin_tick = None;
            return None;
        }
        let now = Instant::now();
        if let Some(prev) = self.last_spin_tick {
            let dt = now.duration_since(prev).as_secs_f32().min(0.25);
            self.angle_deg = (self.angle_deg + dt * SPIN_DEG_PER_SEC).rem_euclid(360.0);
        }
        self.last_spin_tick = Some(now);
        Some(Duration::from_millis(33))
    }

    /// Panel rectangle anchored to the bottom-right corner of the canvas viewport.
    pub fn panel_rect(canvas_rect: Rect) -> Rect {
        let w = PANEL_W.min((canvas_rect.w - MARGIN * 2).max(96));
        let h = PANEL_H.min((canvas_rect.h - MARGIN * 2).max(110));
        let x = canvas_rect.right() - w - MARGIN;
        let y = canvas_rect.bottom() - h - MARGIN;
        Rect::new(x.max(canvas_rect.x + 2), y.max(canvas_rect.y + 2), w, h)
    }

    /// True if the mouse is interacting with or hovering over this panel, so
    /// canvas strokes don't bleed through underneath it.
    pub fn blocks_canvas(&self, canvas_rect: Rect, mouse_x: i32, mouse_y: i32) -> bool {
        if !self.open {
            return false;
        }
        self.dragging || Self::panel_rect(canvas_rect).contains(mouse_x, mouse_y)
    }
}

pub fn show_stack_preview(
    ui: &mut PixUi<'_>,
    canvas_rect: Rect,
    shared_state: &SharedStudioState,
    st: &mut StackPreviewState,
) {
    if !st.open {
        return;
    }

    let win = StackPreviewState::panel_rect(canvas_rect);
    ui.panel(win);

    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 15);
    ui.titlebar(title_r, "2.5D STACK");
    if ui.button(
        Rect::new(title_r.right() - 14, title_r.y + 1, 13, 13),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close 2.5D Stack Preview"),
    ) {
        st.toggle();
        return;
    }

    // Reserve space for two compact control rows at the bottom.
    let controls_h = 34;
    let view_r = Rect::new(
        win.x + 4,
        title_r.bottom() + 3,
        win.w - 8,
        (win.h - 19 - controls_h - 6).max(32),
    );

    // Drag horizontally inside the viewport to rotate the turntable.
    if !ui.modal_blocking {
        if ui.input.left_pressed && view_r.contains(ui.input.mouse_x, ui.input.mouse_y) {
            st.dragging = true;
            st.drag_start_x = ui.input.mouse_x;
            st.drag_start_angle = st.angle_deg;
            st.last_spin_tick = None;
        }
        if st.dragging {
            if ui.input.left_down {
                let dx = ui.input.mouse_x - st.drag_start_x;
                st.angle_deg = (st.drag_start_angle + dx as f32 * 2.5).rem_euclid(360.0);
            } else {
                st.dragging = false;
                if st.spinning {
                    st.last_spin_tick = Some(Instant::now());
                }
            }
        }
    } else if !ui.input.left_down {
        st.dragging = false;
    }

    // Refresh cached stack image when document or options changed.
    let (revision, active_frame, visible_count) = {
        let g = shared_state.lock().expect("studio state lock");
        let vis = g
            .doc
            .frames
            .get(g.doc.active_frame)
            .map(|f| f.layers.iter().filter(|l| l.visible).count())
            .unwrap_or(0);
        (g.revision, g.doc.active_frame, vis)
    };
    let key = StackCacheKey {
        revision,
        frame: active_frame,
        angle_bits: st.angle_deg.to_bits(),
        step: st.step,
        depth_shade: st.depth_shade,
        rotsprite: st.rotsprite,
    };
    if st.cache_key.as_ref() != Some(&key) || st.cache_img.is_none() {
        let opts = st.options();
        let rendered = {
            let g = shared_state.lock().expect("studio state lock");
            render_stack(&g.doc, g.doc.active_frame, opts).ok()
        };
        st.cache_img = rendered;
        st.cache_key = Some(key);
    }

    // Draw viewport frame + checkerboard.
    ui.buf.fill_rect(view_r, RgbaColor::new(18, 18, 24, 255));
    let inner = view_r.inset(1);
    let chk_a = RgbaColor::new(42, 40, 52, 255);
    let chk_b = RgbaColor::new(34, 32, 42, 255);
    ui.buf.set_clip(inner);
    for y in (inner.y..inner.bottom()).step_by(4) {
        for x in (inner.x..inner.right()).step_by(4) {
            let c = if ((x - inner.x) / 4 + (y - inner.y) / 4) % 2 == 0 { chk_a } else { chk_b };
            ui.buf.fill_rect(Rect::new(x, y, 4, 4), c);
        }
    }

    // Blit stacked sprite centered in `inner`.
    if let Some(img) = &st.cache_img {
        let scale = if st.zoom == 0 {
            let sx = (inner.w - 4).max(1) as u32 / img.width.max(1);
            let sy = (inner.h - 4).max(1) as u32 / img.height.max(1);
            sx.min(sy).clamp(1, 4) as i32
        } else {
            st.zoom.clamp(1, 4) as i32
        };
        let draw_w = img.width as i32 * scale;
        let draw_h = img.height as i32 * scale;
        let ox = inner.x + (inner.w - draw_w) / 2;
        let oy = inner.y + (inner.h - draw_h) / 2;
        for py in 0..img.height as i32 {
            let row = (py as usize) * (img.width as usize);
            let dy = oy + py * scale;
            if dy + scale <= inner.y || dy >= inner.bottom() {
                continue;
            }
            for px in 0..img.width as i32 {
                let c = img.pixels[row + px as usize];
                if c.a == 0 {
                    continue;
                }
                let dx = ox + px * scale;
                if dx + scale <= inner.x || dx >= inner.right() {
                    continue;
                }
                ui.buf.fill_rect(Rect::new(dx, dy, scale, scale), c);
            }
        }
    }

    // Angle & slice count overlay in top-left of preview.
    let th = ui.theme();
    let hud = format!("{}d {}z", st.angle_deg.round() as i32 % 360, visible_count);
    ui.buf.draw_text(inner.x + 3, inner.y + 2, &hud, th.text_dim);
    ui.buf.reset_clip();

    if ui.hovered(view_r) {
        ui.set_tooltip("Drag left/right to rotate the 2.5D sprite stack (layers = Z slices)".to_string());
    }

    // Row 1 controls: Spin | Step | Shade
    let left = win.x + 4;
    let y1 = view_r.bottom() + 3;
    let btn_h = 14;
    let gap = 2;
    let avail_w = win.w - 8;
    let w1 = (avail_w - gap * 2) / 3;

    if ui.button(
        Rect::new(left, y1, w1, btn_h),
        "Spin",
        None,
        st.spinning,
        true,
        Some("Auto-rotate turntable"),
    ) {
        st.set_spinning(!st.spinning);
    }

    let step_lbl = format!("Z:{}", st.step);
    let step_r = Rect::new(left + w1 + gap, y1, w1, btn_h);
    if ui.button(
        step_r,
        &step_lbl,
        None,
        st.step > 1,
        true,
        Some("Vertical thickness per layer (click to cycle 1-4, right-click back)"),
    ) {
        st.step = if st.step >= 4 { 1 } else { (st.step + 1).min(MAX_STACK_STEP) };
    } else if !ui.modal_blocking && ui.input.right_pressed && step_r.contains(ui.input.mouse_x, ui.input.mouse_y) {
        st.step = if st.step <= 1 { 4 } else { st.step - 1 };
    }

    if ui.button(
        Rect::new(left + (w1 + gap) * 2, y1, avail_w - (w1 + gap) * 2, btn_h),
        "Shade",
        None,
        st.depth_shade,
        true,
        Some("Darken lower layers for 2.5D depth"),
    ) {
        st.depth_shade = !st.depth_shade;
    }

    // Row 2 controls: RotSprite | Zoom | Reset 0°
    let y2 = y1 + btn_h + 2;
    if ui.button(
        Rect::new(left, y2, w1, btn_h),
        "Crisp",
        None,
        st.rotsprite,
        true,
        Some("RotSprite (Scale2x) rotation for cleaner edges"),
    ) {
        st.rotsprite = !st.rotsprite;
    }

    let zoom_lbl = if st.zoom == 0 { "Fit".to_string() } else { format!("{}x", st.zoom) };
    if ui.button(
        Rect::new(left + w1 + gap, y2, w1, btn_h),
        &zoom_lbl,
        None,
        st.zoom > 0,
        true,
        Some("Preview zoom (Fit, 1x, 2x, 3x, 4x)"),
    ) {
        st.zoom = (st.zoom + 1) % 5;
    }

    if ui.button(
        Rect::new(left + (w1 + gap) * 2, y2, avail_w - (w1 + gap) * 2, btn_h),
        "0 deg",
        None,
        false,
        true,
        Some("Reset rotation angle to 0 degrees"),
    ) {
        st.angle_deg = 0.0;
    }

    let _ = GLYPH_H;
}
