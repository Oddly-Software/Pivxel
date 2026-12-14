//! Live 1x-4x Mini-Preview floating panel (like Aseprite's Preview window).
//! Shows the sprite at actual game resolution while you paint zoomed in,
//! with its own optional live animation playback.

use std::time::{Duration, Instant};

use crate::canvas::{RgbaColor, SharedStudioState};

use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

const PANEL_W: i32 = 128;
const PANEL_H: i32 = 132;
const MARGIN: i32 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
struct MiniCacheKey {
    revision: u64,
    frame: usize,
}

#[derive(Clone, Debug)]
pub struct MiniPreviewState {
    pub open: bool,
    /// `0` = auto-fit; `1..=4` = exact integer zoom (default `2` for crisp 2x).
    pub zoom: u32,
    /// Independent animation playback inside the mini-preview.
    pub playing: bool,
    /// Frame currently shown when `playing` is true.
    pub play_frame: usize,
    last_tick: Option<Instant>,
    accum_secs: f64,
    cache_key: Option<MiniCacheKey>,
    cache_dims: (u32, u32),
    cache_pixels: Vec<RgbaColor>,
}

impl Default for MiniPreviewState {
    fn default() -> Self {
        Self {
            open: false,
            zoom: 2,
            playing: false,
            play_frame: 0,
            last_tick: None,
            accum_secs: 0.0,
            cache_key: None,
            cache_dims: (0, 0),
            cache_pixels: Vec::new(),
        }
    }
}

impl MiniPreviewState {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if !self.open {
            self.last_tick = None;
            self.accum_secs = 0.0;
        } else if self.playing {
            self.last_tick = Some(Instant::now());
        }
    }

    pub fn set_playing(&mut self, playing: bool, start_frame: usize) {
        self.playing = playing;
        if playing {
            self.play_frame = start_frame;
            self.last_tick = Some(Instant::now());
            self.accum_secs = 0.0;
        } else {
            self.last_tick = None;
            self.accum_secs = 0.0;
        }
    }

    /// Advance independent mini-preview animation playback; returns the next
    /// wakeup duration when animating.
    pub fn advance_playback(&mut self, shared_state: &SharedStudioState) -> Option<Duration> {
        if !self.open || !self.playing {
            self.last_tick = None;
            return None;
        }
        let (frame_count, dur_secs) = {
            let g = shared_state.lock().expect("studio state lock");
            let count = g.doc.frames.len();
            if count <= 1 {
                self.play_frame = 0;
                return None;
            }
            let idx = self.play_frame.min(count - 1);
            let ms = g.doc.frame_duration_ms(idx).max(16);
            (count, ms as f64 / 1000.0)
        };
        let now = Instant::now();
        if let Some(prev) = self.last_tick {
            self.accum_secs += now.duration_since(prev).as_secs_f64().min(0.25);
            if self.accum_secs >= dur_secs {
                self.accum_secs -= dur_secs;
                self.play_frame = (self.play_frame + 1) % frame_count;
            }
        }
        self.last_tick = Some(now);
        let remain = (dur_secs - self.accum_secs).clamp(0.016, 0.25);
        Some(Duration::from_secs_f64(remain))
    }

    /// Anchored to the top-right corner of the canvas viewport (so it never
    /// overlaps the bottom-right 2.5D Stack Preview).
    pub fn panel_rect(canvas_rect: Rect) -> Rect {
        let w = PANEL_W.min((canvas_rect.w - MARGIN * 2).max(90));
        let h = PANEL_H.min((canvas_rect.h - MARGIN * 2).max(96));
        let x = canvas_rect.right() - w - MARGIN;
        let y = canvas_rect.y + MARGIN;
        Rect::new(x.max(canvas_rect.x + 2), y, w, h)
    }

    pub fn blocks_canvas(&self, canvas_rect: Rect, mouse_x: i32, mouse_y: i32) -> bool {
        self.open && Self::panel_rect(canvas_rect).contains(mouse_x, mouse_y)
    }
}

pub fn show_mini_preview(
    ui: &mut PixUi<'_>,
    canvas_rect: Rect,
    shared_state: &SharedStudioState,
    st: &mut MiniPreviewState,
) {
    if !st.open {
        return;
    }

    let win = MiniPreviewState::panel_rect(canvas_rect);
    ui.panel(win);

    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 15);
    ui.titlebar(title_r, "PREVIEW");
    if ui.button(
        Rect::new(title_r.right() - 14, title_r.y + 1, 13, 13),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close Mini Preview"),
    ) {
        st.toggle();
        return;
    }

    let controls_h = 18;
    let view_r = Rect::new(
        win.x + 4,
        title_r.bottom() + 3,
        win.w - 8,
        (win.h - 19 - controls_h - 6).max(32),
    );

    let (revision, active_frame, frame_count, doc_w, doc_h) = {
        let g = shared_state.lock().expect("studio state lock");
        (
            g.revision,
            g.doc.active_frame,
            g.doc.frames.len(),
            g.doc.width,
            g.doc.height,
        )
    };
    let show_frame = if st.playing && frame_count > 1 {
        st.play_frame.min(frame_count - 1)
    } else {
        active_frame.min(frame_count.saturating_sub(1))
    };

    let key = MiniCacheKey { revision, frame: show_frame };
    if st.cache_key.as_ref() != Some(&key) || st.cache_dims != (doc_w, doc_h) {
        let pixels = {
            let g = shared_state.lock().expect("studio state lock");
            g.doc.composite_frame(show_frame).unwrap_or_default()
        };
        st.cache_pixels = pixels;
        st.cache_dims = (doc_w, doc_h);
        st.cache_key = Some(key);
    }

    // Checkerboard viewport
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

    let (w, h) = st.cache_dims;
    if w > 0 && h > 0 && st.cache_pixels.len() == (w as usize) * (h as usize) {
        let scale = if st.zoom == 0 {
            let sx = (inner.w - 4).max(1) as u32 / w;
            let sy = (inner.h - 4).max(1) as u32 / h;
            sx.min(sy).clamp(1, 4) as i32
        } else {
            st.zoom.clamp(1, 4) as i32
        };
        let draw_w = w as i32 * scale;
        let draw_h = h as i32 * scale;
        let ox = inner.x + (inner.w - draw_w) / 2;
        let oy = inner.y + (inner.h - draw_h) / 2;
        for py in 0..h as i32 {
            let row = (py as usize) * (w as usize);
            let dy = oy + py * scale;
            if dy + scale <= inner.y || dy >= inner.bottom() {
                continue;
            }
            for px in 0..w as i32 {
                let c = st.cache_pixels[row + px as usize];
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

    let th = ui.theme();
    let hud = if frame_count > 1 {
        format!("F{}/{}", show_frame + 1, frame_count)
    } else {
        format!("{}x{}", doc_w, doc_h)
    };
    ui.buf.draw_text(inner.x + 3, inner.y + 2, &hud, th.text_dim);
    ui.buf.reset_clip();

    // Bottom control row: Play | Zoom (1x / 2x / 3x / 4x / Fit)
    let left = win.x + 4;
    let cy = view_r.bottom() + 3;
    let avail_w = win.w - 8;
    let gap = 2;
    let play_w = (avail_w - gap) / 2;

    let can_play = frame_count > 1;
    if ui.button(
        Rect::new(left, cy, play_w, 14),
        if st.playing { "Pause" } else { "Play" },
        None,
        st.playing,
        can_play,
        Some("Play/pause animation inside the preview"),
    ) {
        st.set_playing(!st.playing, active_frame);
    }

    let zoom_lbl = if st.zoom == 0 { "Fit".to_string() } else { format!("{}x", st.zoom) };
    if ui.button(
        Rect::new(left + play_w + gap, cy, avail_w - play_w - gap, 14),
        &zoom_lbl,
        None,
        st.zoom > 0,
        true,
        Some("Preview scale (1x, 2x, 3x, 4x, Fit)"),
    ) {
        st.zoom = (st.zoom + 1) % 5;
    }
}
