//! Agents gallery: live thumbnails of every named document agents are drawing
//! through MCP, and a large read-only view of one of them.

use std::collections::HashMap;
use std::sync::Arc;

use crate::canvas::RgbaColor;
use crate::mcp::DocRegistry;

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};

const CELL_W: i32 = 104;
const CELL_H: i32 = 104 + GLYPH_H * 2 + 6;
const CELL_GAP: i32 = 8;
const THUMB_PAD: i32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentAction {
    /// Copy this document into the main editor (one undo step) and switch to it.
    OpenCopy(String),
}

struct Cached {
    revision: u64,
    frame: usize,
    width: u32,
    height: u32,
    last_tool: Option<String>,
    pixels: Arc<Vec<RgbaColor>>,
}

#[derive(Default)]
pub struct AgentGalleryState {
    cache: HashMap<String, Cached>,
    order: Vec<String>,
    /// Document shown large; None shows the grid.
    pub focus: Option<String>,
}

impl AgentGalleryState {
    /// Re-composite only the documents whose revision changed, and forget closed ones.
    pub fn refresh(&mut self, reg: &DocRegistry) {
        let docs = reg.snapshot();
        self.order = docs.iter().map(|(n, _)| n.clone()).collect();
        self.cache.retain(|name, _| self.order.contains(name));
        if let Some(f) = &self.focus {
            if !self.order.contains(f) {
                self.focus = None;
            }
        }
        for (name, state) in docs {
            let g = state.lock().unwrap_or_else(|e| e.into_inner());
            let frame = g.doc.active_frame;
            let up_to_date = self
                .cache
                .get(&name)
                .is_some_and(|c| c.revision == g.revision && c.frame == frame);
            if up_to_date {
                if let Some(c) = self.cache.get_mut(&name) {
                    c.last_tool = g.last_mcp_tool.clone();
                }
                continue;
            }
            let pixels = g.doc.composite_frame(frame).unwrap_or_default();
            self.cache.insert(
                name,
                Cached {
                    revision: g.revision,
                    frame,
                    width: g.doc.width,
                    height: g.doc.height,
                    last_tool: g.last_mcp_tool.clone(),
                    pixels: Arc::new(pixels),
                },
            );
        }
    }

    pub fn count(&self) -> usize {
        self.order.len()
    }
}

/// Draw `pixels` (w x h) centered in `area`, nearest-neighbour scaled to fit:
/// whole-number zoom when it fits, plain sampling when it has to shrink.
fn draw_image(ui: &mut PixUi<'_>, area: Rect, pixels: &[RgbaColor], w: u32, h: u32) {
    let (w, h) = (w as i32, h as i32);
    if w <= 0 || h <= 0 || pixels.len() < (w * h) as usize || area.w <= 0 || area.h <= 0 {
        return;
    }
    let zoom = (area.w / w).min(area.h / h);
    let (dw, dh, scale) = if zoom >= 1 {
        (w * zoom, h * zoom, zoom)
    } else {
        let f = (area.w as f32 / w as f32).min(area.h as f32 / h as f32);
        (((w as f32 * f) as i32).max(1), ((h as f32 * f) as i32).max(1), 1)
    };
    let ox = area.x + (area.w - dw) / 2;
    let oy = area.y + (area.h - dh) / 2;

    // Checkerboard under the sprite so transparent pixels read as transparent.
    let a = RgbaColor::new(58, 56, 68, 255);
    let b = RgbaColor::new(48, 46, 58, 255);
    let sq = 4;
    for cy in (0..dh).step_by(sq as usize) {
        for cx in (0..dw).step_by(sq as usize) {
            let c = if (cx / sq + cy / sq) % 2 == 0 { a } else { b };
            ui.buf.fill_rect(Rect::new(ox + cx, oy + cy, sq.min(dw - cx), sq.min(dh - cy)), c);
        }
    }

    if zoom >= 1 {
        for y in 0..h {
            for x in 0..w {
                let c = pixels[(y * w + x) as usize];
                if c.a != 0 {
                    ui.buf.fill_rect(Rect::new(ox + x * scale, oy + y * scale, scale, scale), c);
                }
            }
        }
    } else {
        for dy in 0..dh {
            let sy = (dy as i64 * h as i64 / dh as i64) as i32;
            for dx in 0..dw {
                let sx = (dx as i64 * w as i64 / dw as i64) as i32;
                let c = pixels[(sy * w + sx) as usize];
                if c.a != 0 {
                    ui.buf.fill_rect(Rect::new(ox + dx, oy + dy, 1, 1), c);
                }
            }
        }
    }
}

fn clip_text(s: &str, max_w: i32) -> String {
    if measure_text(s) <= max_w {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && measure_text(&out) + measure_text("..") > max_w {
        out.pop();
    }
    out.push_str("..");
    out
}

pub fn show_agents(ui: &mut PixUi<'_>, rect: Rect, st: &mut AgentGalleryState) -> Option<AgentAction> {
    let th = ui.theme();
    ui.buf.fill_rect(rect, th.workspace_bg);
    let inner = rect.inset(8);
    let mut out = None;

    if let Some(name) = st.focus.clone() {
        let back = Rect::new(inner.x, inner.y, 54, 14);
        if ui.button(back, "Back", None, false, true, Some("Back to all agent documents")) {
            st.focus = None;
            return None;
        }
        let open = Rect::new(back.right() + 4, inner.y, 132, 14);
        if ui.button(open, "Open copy in editor", None, false, true, Some("Copy this document into the main editor (undoable)")) {
            out = Some(AgentAction::OpenCopy(name.clone()));
        }
        if let Some(c) = st.cache.get(&name) {
            let label = format!("{}  {}x{}  rev {}", name, c.width, c.height, c.revision);
            ui.buf.draw_text(open.right() + 8, inner.y + 3, &label, th.text);
            let area = Rect::new(inner.x, inner.y + 20, inner.w, inner.h - 20);
            ui.sunken(area);
            let pixels = c.pixels.clone();
            let (w, h) = (c.width, c.height);
            draw_image(ui, area.inset(3), &pixels, w, h);
        }
        return out;
    }

    ui.draw_text_shadow(inner.x, inner.y, "Agent documents", th.accent);
    if st.order.is_empty() {
        ui.buf.draw_text(inner.x, inner.y + 16, "No agent documents yet.", th.text_dim);
        ui.buf.draw_text(inner.x, inner.y + 28, "Agents create one with create_canvas (doc: \"auto\").", th.text_dim);
        return None;
    }
    let count = format!("{} open - click one to view it large", st.order.len());
    ui.buf.draw_text(inner.x + 112, inner.y, &count, th.text_dim);

    let top = inner.y + 16;
    let cols = ((inner.w + CELL_GAP) / (CELL_W + CELL_GAP)).max(1);
    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(Rect::new(inner.x, top, inner.w, inner.bottom() - top).intersect(prev_clip));
    let names = st.order.clone();
    for (i, name) in names.iter().enumerate() {
        let col = i as i32 % cols;
        let row = i as i32 / cols;
        let cell = Rect::new(
            inner.x + col * (CELL_W + CELL_GAP),
            top + row * (CELL_H + CELL_GAP),
            CELL_W,
            CELL_H,
        );
        if cell.y >= inner.bottom() {
            break;
        }
        let Some(c) = st.cache.get(name) else { continue };
        let hov = ui.hovered(cell);
        if hov {
            ui.buf.fill_rect(cell, th.panel_hi);
        }
        let thumb = Rect::new(cell.x, cell.y, CELL_W, CELL_W);
        ui.sunken(thumb);
        draw_image(ui, thumb.inset(THUMB_PAD), &c.pixels, c.width, c.height);
        let label = clip_text(name, CELL_W - 4);
        ui.buf.draw_text(cell.x + 2, thumb.bottom() + 3, &label, if hov { th.accent } else { th.text });
        let size = format!("{}x{}", c.width, c.height);
        ui.buf.draw_text(cell.x + 2, thumb.bottom() + 3 + GLYPH_H + 1, &size, th.text_dim);
        if hov {
            let tip = match &c.last_tool {
                Some(t) => format!("{}\nrevision {}, last tool {}", name, c.revision, t),
                None => format!("{}\nrevision {}", name, c.revision),
            };
            ui.set_tooltip(tip);
            if ui.input.left_pressed {
                st.focus = Some(name.clone());
            }
        }
    }
    ui.buf.set_clip(prev_clip);
    out
}
