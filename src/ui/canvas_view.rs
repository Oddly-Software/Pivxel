use crate::canvas::{brush_bounds, brush_offsets, CanvasDocument, RgbaColor, SharedStudioState, TextFont, TextObject, ToolController, ToolKind};

use super::pixui::{InputState, PixUi, Rect, SimpleKey};
use super::{CanvasViewportState, Vec2};

const MAX_TEXT_CHARS: usize = 512;

#[derive(Clone, Debug)]
struct TextEditSession {
    frame: usize,
    layer: usize,
    object: TextObject,
    before: CanvasDocument,
    cursor: usize,
    anchor: usize,
    dirty: bool,
    created_layer: bool,
    drag: Option<(i32, i32, i32, i32)>,
}

/// State for the on-canvas bitmap text tool. Edits are live in the document,
/// then committed as one undo step when the user leaves text editing.
#[derive(Clone, Debug)]
pub struct TextToolState {
    edit: Option<TextEditSession>,
    pub default_scale_tenths: u16,
    pub default_font: TextFont,
    pub scale_input: String,
    pub scale_input_dirty: bool,
}

impl Default for TextToolState {
    fn default() -> Self {
        Self {
            edit: None,
            default_scale_tenths: 10,
            default_font: TextFont::Standard,
            scale_input: "1.0".into(),
            scale_input_dirty: false,
        }
    }
}

impl TextToolState {
    pub fn is_editing(&self) -> bool { self.edit.is_some() }

    pub fn target(&self) -> Option<(usize, usize)> {
        self.edit.as_ref().map(|e| (e.frame, e.layer))
    }

    pub fn finish(&mut self, shared_state: &SharedStudioState) -> bool {
        let Some(edit) = self.edit.take() else { return false };
        let mut g = shared_state.lock().expect("studio state lock");
        if edit.created_layer && edit.object.text.is_empty() {
            g.doc = edit.before;
            g.revision += 1;
            return true;
        }
        if edit.dirty {
            if edit.object.text.is_empty() {
                if let Some(layer) = g.doc.frames.get_mut(edit.frame).and_then(|f| f.layers.get_mut(edit.layer)) {
                    layer.text = None;
                }
            }
            g.history.push(edit.before);
            g.revision += 1;
        }
        true
    }

    pub fn handle_keyboard(&mut self, shared_state: &SharedStudioState, input: &InputState) -> bool {
        let Some(edit) = self.edit.as_mut() else { return false };
        let mut chars: Vec<char> = edit.object.text.chars().collect();
        edit.cursor = edit.cursor.min(chars.len());
        edit.anchor = edit.anchor.min(chars.len());
        let mut changed = false;
        let mut finish = false;

        fn selected(edit: &TextEditSession) -> (usize, usize) {
            (edit.cursor.min(edit.anchor), edit.cursor.max(edit.anchor))
        }
        fn delete_selected(edit: &mut TextEditSession, chars: &mut Vec<char>) -> bool {
            let (a, b) = selected(edit);
            if a == b { return false; }
            chars.drain(a..b);
            edit.cursor = a;
            edit.anchor = a;
            true
        }
        fn insert_char(edit: &mut TextEditSession, chars: &mut Vec<char>, ch: char) -> bool {
            if chars.len() >= MAX_TEXT_CHARS { return false; }
            delete_selected(edit, chars);
            chars.insert(edit.cursor, ch);
            edit.cursor += 1;
            edit.anchor = edit.cursor;
            true
        }
        fn move_cursor(edit: &mut TextEditSession, next: usize, extend: bool) {
            edit.cursor = next;
            if !extend { edit.anchor = next; }
        }

        if input.ctrl && input.keys_pressed.contains(&SimpleKey::Char('a')) {
            edit.anchor = 0;
            edit.cursor = chars.len();
        } else {
            for key in &input.keys_pressed {
                match key {
                    SimpleKey::Escape => finish = true,
                    SimpleKey::Enter => changed |= insert_char(edit, &mut chars, '\n'),
                    SimpleKey::Backspace => {
                        let removed_selection = delete_selected(edit, &mut chars);
                        if removed_selection {
                            changed = true;
                        } else if edit.cursor > 0 {
                            chars.remove(edit.cursor - 1);
                            edit.cursor -= 1;
                            edit.anchor = edit.cursor;
                            changed = true;
                        }
                    }
                    SimpleKey::Delete => {
                        let removed_selection = delete_selected(edit, &mut chars);
                        if removed_selection {
                            changed = true;
                        } else if edit.cursor < chars.len() {
                            chars.remove(edit.cursor);
                            changed = true;
                        }
                    }
                    SimpleKey::Left | SimpleKey::Right => {
                        if !input.shift && edit.cursor != edit.anchor {
                            let (a, b) = selected(edit);
                            move_cursor(edit, if *key == SimpleKey::Left { a } else { b }, false);
                        } else {
                            let next = if *key == SimpleKey::Left { edit.cursor.saturating_sub(1) } else { (edit.cursor + 1).min(chars.len()) };
                            move_cursor(edit, next, input.shift);
                        }
                    }
                    SimpleKey::Home | SimpleKey::End => {
                        let line_start = chars[..edit.cursor].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
                        let line_end = chars[edit.cursor..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| edit.cursor + i);
                        move_cursor(edit, if *key == SimpleKey::Home { line_start } else { line_end }, input.shift);
                    }
                    SimpleKey::Up | SimpleKey::Down => {
                        let line_start = chars[..edit.cursor].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
                        let column = edit.cursor - line_start;
                        let line_end = chars[edit.cursor..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| edit.cursor + i);
                        if *key == SimpleKey::Up && line_start > 0 {
                            let prev_end = line_start - 1;
                            let prev_start = chars[..prev_end].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
                            move_cursor(edit, (prev_start + column).min(prev_end), input.shift);
                        } else if *key == SimpleKey::Down && line_end < chars.len() {
                            let next_start = line_end + 1;
                            let next_end = chars[next_start..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| next_start + i);
                            move_cursor(edit, (next_start + column).min(next_end), input.shift);
                        }
                    }
                    _ => {}
                }
            }
            for ch in input.typed_chars.iter().copied().filter(|c| !c.is_control()) {
                changed |= insert_char(edit, &mut chars, ch);
            }
        }

        if changed {
            edit.object.text = chars.into_iter().collect();
            edit.dirty = true;
            let frame = edit.frame;
            let layer = edit.layer;
            let object = edit.object.clone();
            let mut g = shared_state.lock().expect("studio state lock");
            let (w, h) = (g.doc.width, g.doc.height);
            if let Some(layer) = g.doc.frames.get_mut(frame).and_then(|f| f.layers.get_mut(layer)) {
                layer.text = Some(object.clone());
                layer.pixels = object.rasterize(w, h);
                g.revision += 1;
            }
        }
        if finish { self.finish(shared_state); }
        true
    }

    pub fn adjust_scale(&mut self, shared_state: &SharedStudioState, delta: i16) {
        let current = self.edit.as_ref().map(|edit| edit.object.scale_tenths()).unwrap_or_else(|| {
            let g = shared_state.lock().expect("studio state lock");
            g.doc.active_layer_ref().text.as_ref().map_or(self.default_scale_tenths, TextObject::scale_tenths)
        });
        self.set_scale_tenths(shared_state, (current as i32 + delta as i32).clamp(1, 80) as u16);
    }

    pub fn set_scale_tenths(&mut self, shared_state: &SharedStudioState, scale_tenths: u16) {
        let scale_tenths = scale_tenths.clamp(1, 80);
        if let Some(edit) = self.edit.as_mut() {
            if edit.object.scale_tenths() == scale_tenths { return; }
            edit.object.set_scale_tenths(scale_tenths);
            edit.dirty = true;
            let (frame, layer, object) = (edit.frame, edit.layer, edit.object.clone());
            let mut g = shared_state.lock().expect("studio state lock");
            let (w, h) = (g.doc.width, g.doc.height);
            if let Some(layer) = g.doc.frames.get_mut(frame).and_then(|f| f.layers.get_mut(layer)) {
                layer.text = Some(object.clone());
                layer.pixels = object.rasterize(w, h);
                g.revision += 1;
            }
            return;
        }

        let mut g = shared_state.lock().expect("studio state lock");
        if g.doc.active_layer_ref().text.is_none() {
            self.default_scale_tenths = scale_tenths;
            return;
        }
        let snapshot = g.doc.clone();
        let (w, h) = (g.doc.width, g.doc.height);
        let layer = g.doc.active_layer_mut();
        if let Some(object) = layer.text.as_mut() {
            if object.scale_tenths() == scale_tenths { return; }
            object.set_scale_tenths(scale_tenths);
            layer.pixels = object.rasterize(w, h);
        }
        g.history.push(snapshot);
        g.revision += 1;
    }

    pub fn set_font(&mut self, shared_state: &SharedStudioState, font: TextFont) {
        if let Some(edit) = self.edit.as_mut() {
            if edit.object.font == font { return; }
            edit.object.font = font;
            edit.dirty = true;
            let (frame, layer, object) = (edit.frame, edit.layer, edit.object.clone());
            let mut g = shared_state.lock().expect("studio state lock");
            let (w, h) = (g.doc.width, g.doc.height);
            if let Some(layer) = g.doc.frames.get_mut(frame).and_then(|f| f.layers.get_mut(layer)) {
                layer.text = Some(object.clone());
                layer.pixels = object.rasterize(w, h);
                g.revision += 1;
            }
            return;
        }

        let mut g = shared_state.lock().expect("studio state lock");
        if g.doc.active_layer_ref().text.is_none() {
            self.default_font = font;
            return;
        }
        let snapshot = g.doc.clone();
        let (w, h) = (g.doc.width, g.doc.height);
        let layer = g.doc.active_layer_mut();
        if let Some(object) = layer.text.as_mut() {
            if object.font == font { return; }
            object.font = font;
            layer.pixels = object.rasterize(w, h);
        }
        g.history.push(snapshot);
        g.revision += 1;
    }

    fn handle_pointer(
        &mut self,
        shared_state: &SharedStudioState,
        input: &InputState,
        focused_input: &mut Option<&'static str>,
        x: i32,
        y: i32,
        hovered: bool,
    ) {
        if input.left_pressed && !hovered {
            self.finish(shared_state);
            *focused_input = None;
        }
        if input.left_pressed && hovered {
            let hit = {
                let g = shared_state.lock().expect("studio state lock");
                g.doc.frames[g.doc.active_frame].layers.iter().enumerate().rev().find_map(|(i, layer)| {
                    let object = layer.text.as_ref()?;
                    let (bx, by, bw, bh) = object.bounds();
                    (layer.visible && !layer.locked && bw > 0 && bh > 0 && x >= bx && y >= by && x < bx + bw && y < by + bh)
                        .then_some((g.doc.active_frame, i, object.clone()))
                })
            };
            if let Some((frame, layer, object)) = hit {
                if self.edit.as_ref().map_or(true, |e| e.frame != frame || e.layer != layer) {
                    self.finish(shared_state);
                    let mut g = shared_state.lock().expect("studio state lock");
                    g.doc.active_layer = layer;
                    let before = g.doc.clone();
                    self.edit = Some(TextEditSession {
                        frame, layer, object: object.clone(), before,
                        cursor: cursor_at(&object, x, y), anchor: cursor_at(&object, x, y),
                        dirty: false, created_layer: false, drag: None,
                    });
                    g.revision += 1;
                } else if let Some(edit) = self.edit.as_mut() {
                    edit.cursor = cursor_at(&object, x, y);
                    edit.anchor = edit.cursor;
                    edit.drag = Some((x, y, object.x, object.y));
                }
                if let Some(edit) = self.edit.as_mut() {
                    edit.drag = Some((x, y, object.x, object.y));
                }
                *focused_input = Some("canvas_text");
            } else {
                self.finish(shared_state);
                let mut g = shared_state.lock().expect("studio state lock");
                let before = g.doc.clone();
                let n = (1..).find(|n| !g.doc.frames[0].layers.iter().any(|l| l.name == format!("Text {}", n))).unwrap_or(1);
                if g.doc.manage_layer("create", &format!("Text {}", n)).is_ok() {
                    let frame = g.doc.active_frame;
                    let layer = g.doc.active_layer;
                    let (w, h) = (g.doc.width, g.doc.height);
                    let mut object = TextObject::new("", x, y, g.doc.constrain(g.primary_color));
                    object.set_scale_tenths(self.default_scale_tenths);
                    object.font = self.default_font;
                    let target = &mut g.doc.frames[frame].layers[layer];
                    target.text = Some(object.clone());
                    target.pixels = object.rasterize(w, h);
                    self.edit = Some(TextEditSession {
                        frame, layer, object, before,
                        cursor: 0, anchor: 0, dirty: true, created_layer: true,
                        drag: None,
                    });
                    g.revision += 1;
                }
                *focused_input = Some("canvas_text");
            }
        }

        if let Some(edit) = self.edit.as_mut() {
            if !input.left_down { edit.drag = None; }
            else if let Some((sx, sy, ox, oy)) = edit.drag {
                let nx = ox + x - sx;
                let ny = oy + y - sy;
                if nx != edit.object.x || ny != edit.object.y {
                    edit.object.x = nx;
                    edit.object.y = ny;
                    edit.dirty = true;
                    let (frame, layer, object) = (edit.frame, edit.layer, edit.object.clone());
                    let mut g = shared_state.lock().expect("studio state lock");
                    let (w, h) = (g.doc.width, g.doc.height);
                    if let Some(layer) = g.doc.frames.get_mut(frame).and_then(|f| f.layers.get_mut(layer)) {
                        layer.text = Some(object.clone());
                        layer.pixels = object.rasterize(w, h);
                        g.revision += 1;
                    }
                }
            }
        }
    }
}

fn cursor_at(object: &TextObject, x: i32, y: i32) -> usize {
    let line_h = object.scale_length(object.line_height()).max(1);
    let advance = object.scale_length(object.char_advance()).max(1);
    let lines: Vec<&str> = object.text.split('\n').collect();
    let line = ((y - object.y).div_euclid(line_h)).clamp(0, lines.len().saturating_sub(1) as i32) as usize;
    let col = ((x - object.x + advance / 2).div_euclid(advance)).max(0) as usize;
    let prefix: usize = lines.iter().take(line).map(|s| s.chars().count() + 1).sum();
    prefix + col.min(lines.get(line).map_or(0, |s| s.chars().count()))
}

fn cursor_position(object: &TextObject, cursor: usize) -> (i32, i32) {
    let text: Vec<char> = object.text.chars().collect();
    let cursor = cursor.min(text.len());
    let before = &text[..cursor];
    let line = before.iter().filter(|c| **c == '\n').count() as i32;
    let col = before.iter().rev().take_while(|c| **c != '\n').count() as i32;
    (
        object.x + object.scale_length(col * object.char_advance()),
        object.y + object.scale_length(line * object.line_height()),
    )
}

#[derive(Clone, Debug, Default)]
pub struct CanvasCache {
    pixels: Vec<RgbaColor>,
    reference: Vec<RgbaColor>,
    onion_prev: Vec<RgbaColor>,
    onion_next: Vec<RgbaColor>,
    last_onion: bool,
    last_revision: u64,
    last_frame: usize,
    last_dims: (u32, u32),
    /// Which frame each animated tile showed at the last composite.
    last_anim: Vec<u32>,
    eyedropper_dragging: bool,
    /// Tiled mode: offset (in canvas pixels) of the copy the current drag
    /// started on, so the drag maps onto the real canvas.
    stroke_offset: (i32, i32),
}

impl CanvasCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn last_dims(&self) -> (u32, u32) {
        self.last_dims
    }

    pub fn pixels(&self) -> &[RgbaColor] {
        &self.pixels
    }

    pub fn clear_interaction(&mut self) {
        self.eyedropper_dragging = false;
    }

    pub fn sync(&mut self, shared_state: &SharedStudioState, onion: bool, t_ms: u64) -> (u32, u32) {
        let guard = shared_state.lock().expect("studio state lock");
        let anim = guard.doc.tileset.as_ref().map(|t| t.anim_key(t_ms)).unwrap_or_default();
        let revision = guard.revision;
        let active_frame = guard.doc.active_frame;
        let width = guard.doc.width;
        let height = guard.doc.height;
        let expected_len = (width as usize).saturating_mul(height as usize);

        if self.pixels.is_empty()
            || revision != self.last_revision
            || active_frame != self.last_frame
            || (width, height) != self.last_dims
            || self.pixels.len() != expected_len
            || onion != self.last_onion
            || anim != self.last_anim
        {
            self.pixels = guard.doc.composite_frame_at(active_frame, t_ms).unwrap_or_default();
            self.last_anim = anim;
            self.reference = guard
                .reference
                .as_ref()
                .filter(|r| r.visible)
                .map(|r| r.aligned(width, height))
                .unwrap_or_default();
            let frames = guard.doc.frames.len();
            let onion_frame = |i: Option<usize>| -> Vec<RgbaColor> {
                match i {
                    Some(i) if onion && i < frames && i != active_frame => {
                        guard.doc.composite_frame(i).unwrap_or_default()
                    }
                    _ => Vec::new(),
                }
            };
            self.onion_prev = onion_frame(active_frame.checked_sub(1));
            self.onion_next = onion_frame(Some(active_frame + 1));
            self.last_onion = onion;
            self.last_revision = revision;
            self.last_frame = active_frame;
            self.last_dims = (width, height);
        }

        (width, height)
    }
}

pub struct CanvasViewOutput {
    pub used_space_for_pan: bool,
}

/// Faint, tinted copy of a neighbouring frame's pixel for onion skinning.
fn onion_tint(p: RgbaColor, tint: (u8, u8, u8)) -> RgbaColor {
    let mix = |a: u8, b: u8| ((a as u16 + 2 * b as u16) / 3) as u8;
    RgbaColor::new(mix(p.r, tint.0), mix(p.g, tint.1), mix(p.b, tint.2), (p.a as u16 * 90 / 255) as u8)
}

fn screen_to_pixel_unclamped(
    mx: f32,
    my: f32,
    canvas_x: f32,
    canvas_y: f32,
    zoom: f32,
) -> (i32, i32) {
    let px = ((mx - canvas_x) / zoom).floor() as i32;
    let py = ((my - canvas_y) / zoom).floor() as i32;
    (px, py)
}

#[cfg(test)]
fn screen_to_pixel(
    mx: f32,
    my: f32,
    canvas_x: f32,
    canvas_y: f32,
    zoom: f32,
    width: u32,
    height: u32,
) -> Option<(i32, i32)> {
    let (px, py) = screen_to_pixel_unclamped(mx, my, canvas_x, canvas_y, zoom);
    if px >= 0 && py >= 0 && px < width as i32 && py < height as i32 {
        Some((px, py))
    } else {
        None
    }
}

pub fn show_canvas_view(
    ui: &mut PixUi<'_>,
    avail_rect: Rect,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    active_tool: ToolKind,
    text_tool: &mut TextToolState,
    viewport: &mut CanvasViewportState,
    cache: &mut CanvasCache,
) -> CanvasViewOutput {
    let mut output = CanvasViewOutput {
        used_space_for_pan: false,
    };

    let (doc_w, doc_h, brush_size, brush_circle) = {
        let guard = shared_state.lock().expect("studio state lock");
        (guard.doc.width, guard.doc.height, guard.brush_size, guard.brush_circle)
    };

    if text_tool.edit.as_ref().is_some_and(|e| e.frame != shared_state.lock().expect("studio state lock").doc.active_frame) {
        text_tool.finish(shared_state);
        *ui.focused_input = None;
    }

    if cache.last_dims() != (0, 0) && (doc_w, doc_h) != cache.last_dims() {
        viewport.reset_view();
    }

    if viewport.needs_fit && avail_rect.w > 0 && avail_rect.h > 0 {
        viewport.fit_to_rect(
            Vec2::new(avail_rect.w as f32, avail_rect.h as f32),
            doc_w,
            doc_h,
        );
    }

    let hovered = ui.hovered(avail_rect);
    let space_down = ui.input.space_down;

    if hovered
        && (ui.input.middle_down
            || ui.input.right_down
            || (space_down && ui.input.left_down))
    {
        let (dx, dy) = ui.input.drag_delta();
        viewport.pan.x += dx as f32;
        viewport.pan.y += dy as f32;
        if space_down && ui.input.left_down && (dx != 0 || dy != 0) {
            output.used_space_for_pan = true;
        }
    }

    let center_x = avail_rect.x as f32 + avail_rect.w as f32 * 0.5;
    let center_y = avail_rect.y as f32 + avail_rect.h as f32 * 0.5;

    if hovered && ui.input.scroll_y.abs() > 0.0 {
        let old_zoom = viewport.zoom;
        let factor = (1.18_f32).powf(ui.input.scroll_y);
        let new_zoom = (old_zoom * factor).clamp(1.0, 64.0);
        if (new_zoom - old_zoom).abs() > f32::EPSILON {
            // Keep the canvas-space point under the cursor anchored during zoom.
            let old_cx = center_x + viewport.pan.x;
            let old_cy = center_y + viewport.pan.y;
            let rel_x = (ui.input.mouse_x as f32 - old_cx) / old_zoom;
            let rel_y = (ui.input.mouse_y as f32 - old_cy) / old_zoom;
            viewport.pan.x = ui.input.mouse_x as f32 - center_x - rel_x * new_zoom;
            viewport.pan.y = ui.input.mouse_y as f32 - center_y - rel_y * new_zoom;
            viewport.zoom = new_zoom;
        }
    }

    let zoom = viewport.zoom;
    let canvas_w_px = doc_w as f32 * zoom;
    let canvas_h_px = doc_h as f32 * zoom;
    let canvas_x = (center_x + viewport.pan.x - canvas_w_px * 0.5).floor();
    let canvas_y = (center_y + viewport.pan.y - canvas_h_px * 0.5).floor();
    let canvas_rect = Rect::new(
        canvas_x as i32,
        canvas_y as i32,
        canvas_w_px.ceil() as i32,
        canvas_h_px.ceil() as i32,
    );

    let mx = ui.input.mouse_x as f32;
    let my = ui.input.mouse_y as f32;

    // Tiled mode: copies of the canvas around it; (ext_x0..ext_x1, ext_y0..ext_y1)
    // is the area they cover, in canvas pixels.
    let (tiled, tiled_dim) = {
        let g = shared_state.lock().expect("studio state lock");
        (g.tiled, g.tiled_dim)
    };
    let (ncx, ncy) = tiled.copies();
    let (dw, dh) = (doc_w as i32, doc_h as i32);
    let (ext_x0, ext_y0, ext_x1, ext_y1) = (-ncx * dw, -ncy * dh, (1 + ncx) * dw, (1 + ncy) * dh);
    let tiled_rect = Rect::new(
        (canvas_x + ext_x0 as f32 * zoom).floor() as i32,
        (canvas_y + ext_y0 as f32 * zoom).floor() as i32,
        ((ext_x1 - ext_x0) as f32 * zoom).ceil() as i32,
        ((ext_y1 - ext_y0) as f32 * zoom).ceil() as i32,
    );
    let in_extent = |(px, py): (i32, i32)| px >= ext_x0 && py >= ext_y0 && px < ext_x1 && py < ext_y1;

    // Hovered canvas pixel as on screen (may lie on a tiled copy).
    let hover_raw = Some(screen_to_pixel_unclamped(mx, my, canvas_x, canvas_y, zoom))
        .filter(|p| hovered && in_extent(*p));
    viewport.hovered_pixel = hover_raw.map(|(x, y)| tiled.wrap(x, y, dw, dh));

    if !ui.input.left_down
        || space_down
        || ui.modal_blocking
        || active_tool != ToolKind::Eyedropper
    {
        cache.eyedropper_dragging = false;
    }

    tool_ctrl.shift = ui.input.shift;
    tool_ctrl.ctrl = ui.input.ctrl;
    let (iso, iso_tile_w) = {
        let g = shared_state.lock().expect("studio state lock");
        (g.iso, g.iso_tile_w.max(4) as i32)
    };

    if active_tool == ToolKind::Text && !space_down && !ui.modal_blocking {
        let (px, py) = screen_to_pixel_unclamped(mx, my, canvas_x, canvas_y, zoom);
        text_tool.handle_pointer(
            shared_state,
            ui.input,
            ui.focused_input,
            px,
            py,
            hovered && canvas_rect.contains(ui.input.mouse_x, ui.input.mouse_y),
        );
    } else if active_tool != ToolKind::Text && !space_down && !ui.modal_blocking {
        if text_tool.is_editing() {
            text_tool.finish(shared_state);
            *ui.focused_input = None;
        }
        if ui.input.left_pressed && hovered {
            if let Some((px, py)) = hover_raw {
                if active_tool == ToolKind::Eyedropper && ui.input.left_down {
                    cache.eyedropper_dragging = true;
                }
                cache.stroke_offset = (px.div_euclid(dw) * dw, py.div_euclid(dh) * dh);
                let (ox, oy) = cache.stroke_offset;
                let mut guard = shared_state.lock().expect("studio state lock");
                tool_ctrl.begin_stroke(&mut guard, active_tool, px - ox, py - oy);
            }
        } else if ui.input.left_down
            && (tool_ctrl.is_stroke_active()
                || (cache.eyedropper_dragging && active_tool == ToolKind::Eyedropper))
        {
            if hovered {
                let (px, py) = screen_to_pixel_unclamped(mx, my, canvas_x, canvas_y, zoom);
                let (ox, oy) = cache.stroke_offset;
                let mut guard = shared_state.lock().expect("studio state lock");
                tool_ctrl.continue_stroke(&mut guard, active_tool, px - ox, py - oy);
            }
        }

        if !ui.input.left_down && tool_ctrl.is_stroke_active() {
            let mut guard = shared_state.lock().expect("studio state lock");
            tool_ctrl.end_stroke(&mut guard);
        }
    } else {
        cache.eyedropper_dragging = false;
        if tool_ctrl.is_stroke_active() {
            let mut guard = shared_state.lock().expect("studio state lock");
            tool_ctrl.end_stroke(&mut guard);
        }
    }

    cache.sync(shared_state, viewport.onion_skin, ui.start_time.elapsed().as_millis() as u64);
    let selection = shared_state.lock().expect("studio state lock").selection.clone();

    // Render workspace background
    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(avail_rect.intersect(prev_clip));
    let th = ui.theme();
    ui.buf.fill_rect(avail_rect, th.workspace_bg);

    // Subtle drop shadow behind canvas
    let shadow_rect = Rect::new(
        tiled_rect.x + 2,
        tiled_rect.y + 2,
        tiled_rect.w,
        tiled_rect.h,
    );
    ui.buf
        .fill_rect(shadow_rect, RgbaColor::new(14, 12, 20, 255));

    // Checkerboard + nearest-neighbor integer pixel blit (plus tiled copies)
    let vis = tiled_rect.intersect(avail_rect);
    let expected_len = (doc_w as usize).saturating_mul(doc_h as usize);
    if !vis.is_empty() && cache.pixels.len() == expected_len {
        let light = viewport.look.checker_light;
        let dark = viewport.look.checker_dark;
        let checker_cell = if zoom >= 12.0 {
            (zoom * 0.5).floor().max(4.0) as i32
        } else {
            4
        };
        // Copies are shaded a little so the real canvas stands out.
        let copy_shade = RgbaColor::new(14, 12, 20, 96);

        for sy in vis.y..vis.bottom() {
            let ry = ((sy as f32 - canvas_y) / zoom).floor() as i32;
            if ry < ext_y0 || ry >= ext_y1 {
                continue;
            }
            let cy = ry.rem_euclid(dh);
            let row_offset = (cy as u32 * doc_w) as usize;
            let chk_y = (sy - canvas_rect.y).div_euclid(checker_cell);

            for sx in vis.x..vis.right() {
                let rx = ((sx as f32 - canvas_x) / zoom).floor() as i32;
                if rx < ext_x0 || rx >= ext_x1 {
                    continue;
                }
                let cx = rx.rem_euclid(dw);
                let is_copy = tiled_dim && (rx != cx || ry != cy);
                let src = cache.pixels[row_offset + cx as usize];
                if src.a == 255 {
                    ui.buf.put_pixel(sx, sy, src);
                } else {
                    let chk_x = (sx - canvas_rect.x).div_euclid(checker_cell);
                    let bg = if (chk_x + chk_y) % 2 == 0 { light } else { dark };
                    ui.buf.put_pixel(sx, sy, bg);
                    if let Some(r) = cache.reference.get(row_offset + cx as usize) {
                        ui.buf.put_pixel(sx, sy, *r);
                    }
                    let i = row_offset + cx as usize;
                    if let Some(p) = cache.onion_prev.get(i).filter(|p| p.a > 0) {
                        ui.buf.put_pixel(sx, sy, onion_tint(*p, viewport.look.onion_prev));
                    }
                    if let Some(p) = cache.onion_next.get(i).filter(|p| p.a > 0) {
                        ui.buf.put_pixel(sx, sy, onion_tint(*p, viewport.look.onion_next));
                    }
                    if src.a > 0 {
                        ui.buf.put_pixel(sx, sy, src);
                    }
                }
                if is_copy {
                    ui.buf.put_pixel(sx, sy, copy_shade);
                }
            }
        }
    }

    // Optional 1x1 pixel grid overlay
    if viewport.show_grid && zoom >= 3.0 && !vis.is_empty() {
        let grid_col = viewport.look.grid;
        let x_start = ((vis.x as f32 - canvas_x) / zoom)
            .floor()
            .clamp(ext_x0 as f32, ext_x1 as f32) as i32;
        let x_end = ((vis.right() as f32 - canvas_x) / zoom)
            .ceil()
            .clamp(ext_x0 as f32, ext_x1 as f32) as i32;
        let y_start = ((vis.y as f32 - canvas_y) / zoom)
            .floor()
            .clamp(ext_y0 as f32, ext_y1 as f32) as i32;
        let y_end = ((vis.bottom() as f32 - canvas_y) / zoom)
            .ceil()
            .clamp(ext_y0 as f32, ext_y1 as f32) as i32;

        for gx in x_start..=x_end {
            let sx = (canvas_x + gx as f32 * zoom).floor() as i32;
            ui.buf
                .fill_rect(Rect::new(sx, vis.y, 1, vis.h), grid_col);
        }
        for gy in y_start..=y_end {
            let sy = (canvas_y + gy as f32 * zoom).floor() as i32;
            ui.buf
                .fill_rect(Rect::new(vis.x, sy, vis.w, 1), grid_col);
        }
    }

    // Isometric 2:1 diamond grid. Lines x - 2y = k*tw and x + 2y = k*tw
    // (in canvas pixels), traced one screen column at a time.
    if iso && !vis.is_empty() {
        let mut col = viewport.look.grid;
        col.a = col.a.saturating_add(70);
        let (dw, dh) = (doc_w as f32, doc_h as f32);
        let tw = iso_tile_w as f32;
        let k_lo = (-(2.0 * dh) / tw).floor() as i32;
        let k_hi = ((dw + 2.0 * dh) / tw).ceil() as i32;
        let prev = ui.buf.clip_rect();
        ui.buf.set_clip(vis.intersect(prev));
        for sx in vis.x..vis.right() {
            let u = (sx as f32 + 0.5 - canvas_x) / zoom;
            if u < 0.0 || u > dw {
                continue;
            }
            for k in k_lo..=k_hi {
                let a = k as f32 * tw;
                for v in [(u - a) / 2.0, (a - u) / 2.0] {
                    if (0.0..=dh).contains(&v) {
                        let sy = (canvas_y + v * zoom).floor() as i32;
                        ui.buf.put_pixel(sx, sy, col);
                    }
                }
            }
        }
        ui.buf.set_clip(prev);
    }

    // Crisp outer frame around canvas (around all copies in tiled mode, so
    // nothing is drawn over the seams)
    ui.buf.stroke_rect(
        Rect::new(
            tiled_rect.x - 1,
            tiled_rect.y - 1,
            tiled_rect.w + 2,
            tiled_rect.h + 2,
        ),
        th.outline,
    );

    // Marching-ants outline of a shaped selection: every edge between a
    // selected and an unselected pixel, over the part that is on screen.
    let phase = (ui.start_time.elapsed().as_millis() / 150) as i32;
    let ant = |d: i32| {
        if (d + phase).rem_euclid(8) < 4 { RgbaColor::WHITE } else { RgbaColor::new(20, 18, 28, 255) }
    };
    if let Some(sel) = selection.as_ref().filter(|s| !s.is_rect()) {
        let sx = |x: i32| (canvas_x + x as f32 * zoom).floor() as i32;
        let sy = |y: i32| (canvas_y + y as f32 * zoom).floor() as i32;
        let cx0 = (((avail_rect.x as f32 - canvas_x) / zoom).floor() as i32).max(sel.x);
        let cx1 = (((avail_rect.right() as f32 - canvas_x) / zoom).ceil() as i32).min(sel.x + sel.w as i32);
        let cy0 = (((avail_rect.y as f32 - canvas_y) / zoom).floor() as i32).max(sel.y);
        let cy1 = (((avail_rect.bottom() as f32 - canvas_y) / zoom).ceil() as i32).min(sel.y + sel.h as i32);
        for cy in cy0..cy1 {
            for cx in cx0..cx1 {
                if !sel.contains(cx, cy) {
                    continue;
                }
                let (x0, y0, x1, y1) = (sx(cx), sy(cy), sx(cx + 1) - 1, sy(cy + 1) - 1);
                if !sel.contains(cx, cy - 1) {
                    for x in x0..=x1 {
                        ui.buf.put_pixel(x, y0, ant(x + y0));
                    }
                }
                if !sel.contains(cx, cy + 1) {
                    for x in x0..=x1 {
                        ui.buf.put_pixel(x, y1, ant(x + y1));
                    }
                }
                if !sel.contains(cx - 1, cy) {
                    for y in y0..=y1 {
                        ui.buf.put_pixel(x0, y, ant(x0 + y));
                    }
                }
                if !sel.contains(cx + 1, cy) {
                    for y in y0..=y1 {
                        ui.buf.put_pixel(x1, y, ant(x1 + y));
                    }
                }
            }
        }
    }

    // Lasso path while dragging, closed back to where it started.
    let lasso = tool_ctrl.lasso_path();
    if active_tool == ToolKind::Lasso && !lasso.is_empty() {
        let center = |(x, y): (i32, i32)| {
            ((canvas_x + (x as f32 + 0.5) * zoom).floor() as i32, (canvas_y + (y as f32 + 0.5) * zoom).floor() as i32)
        };
        let mut pts: Vec<(i32, i32)> = lasso.iter().map(|p| center(*p)).collect();
        pts.push(pts[0]);
        for seg in pts.windows(2) {
            for (x, y) in crate::canvas::bresenham_line(seg[0].0, seg[0].1, seg[1].0, seg[1].1) {
                ui.buf.put_pixel(x, y, ant(x + y));
            }
        }
    }

    // Marching-ants selection outline
    if let Some(sel) = selection.filter(|s| s.is_rect()) {
        let x0 = (canvas_x + sel.x as f32 * zoom).floor() as i32;
        let y0 = (canvas_y + sel.y as f32 * zoom).floor() as i32;
        let x1 = (canvas_x + (sel.x + sel.w as i32) as f32 * zoom).floor() as i32 - 1;
        let y1 = (canvas_y + (sel.y + sel.h as i32) as f32 * zoom).floor() as i32 - 1;
        for x in x0..=x1 {
            ui.buf.put_pixel(x, y0, ant(x - x0));
            ui.buf.put_pixel(x, y1, ant(x1 - x));
        }
        for y in y0..=y1 {
            ui.buf.put_pixel(x1, y, ant(y - y0));
            ui.buf.put_pixel(x0, y, ant(y1 - y));
        }
    }

    // Symmetry axes (dashed, through the canvas center)
    let (axis_x, axis_y) = {
        let g = shared_state.lock().expect("studio state lock");
        let on = !g.doc.is_tile_layer();
        (g.mirror_x && on, g.mirror_y && on)
    };
    if (axis_x || axis_y) && !vis.is_empty() {
        let col = RgbaColor::new(90, 220, 255, 230);
        if axis_x {
            let sx = (canvas_x + doc_w as f32 * zoom / 2.0).floor() as i32;
            for sy in vis.y..vis.bottom() {
                if (sy / 3) % 2 == 0 {
                    ui.buf.put_pixel(sx, sy, col);
                }
            }
        }
        if axis_y {
            let sy = (canvas_y + doc_h as f32 * zoom / 2.0).floor() as i32;
            for sx in vis.x..vis.right() {
                if (sx / 3) % 2 == 0 {
                    ui.buf.put_pixel(sx, sy, col);
                }
            }
        }
    }

    // Gradient drag: dotted guide from the start point to the cursor.
    if let Some(((x0, y0), (x1, y1))) = tool_ctrl.gradient_line() {
        let center = |px: i32, py: i32| {
            (
                (canvas_x + (px as f32 + 0.5) * zoom).floor() as i32,
                (canvas_y + (py as f32 + 0.5) * zoom).floor() as i32,
            )
        };
        let (s0, s1) = (center(x0, y0), center(x1, y1));
        for (i, (sx, sy)) in crate::canvas::bresenham_line(s0.0, s0.1, s1.0, s1.1).into_iter().enumerate() {
            let col = if (i / 3) % 2 == 0 { RgbaColor::WHITE } else { RgbaColor::new(20, 18, 28, 255) };
            ui.buf.put_pixel(sx, sy, col);
        }
        for (sx, sy) in [s0, s1] {
            ui.buf.stroke_rect(Rect::new(sx - 2, sy - 2, 5, 5), th.accent);
        }
    }

    // Tilemap layer: tile grid, a ghost of the brush tile, and a cell reticle.
    let tile_info = {
        let g = shared_state.lock().expect("studio state lock");
        match (&g.doc.tileset, g.doc.is_tile_layer()) {
            (Some(ts), true) => {
                // Terrain brush previews its centre tile.
                let id = match g.brush_terrain() {
                    Some(t) => ts.terrains[t].pick(15).unwrap_or(0),
                    None => g.active_tile,
                };
                let flags = if g.brush_terrain().is_some() { 0 } else { g.tile_flags };
                Some((ts.tile_w as i32, ts.tile_h as i32, ts.tile(id).map(|t| t.to_vec()), flags))
            }
            _ => None,
        }
    };
    if let Some((tw, th, brush, flags)) = tile_info {
        let sx = |x: i32| (canvas_x + x as f32 * zoom).floor() as i32;
        let sy = |y: i32| (canvas_y + y as f32 * zoom).floor() as i32;
        if (tw as f32 * zoom) >= 6.0 && !vis.is_empty() {
            let col = RgbaColor::new(240, 200, 90, 110);
            for gx in (0..=doc_w as i32).step_by(tw as usize) {
                ui.buf.fill_rect(Rect::new(sx(gx), canvas_rect.y, 1, canvas_rect.h), col);
            }
            for gy in (0..=doc_h as i32).step_by(th as usize) {
                ui.buf.fill_rect(Rect::new(canvas_rect.x, sy(gy), canvas_rect.w, 1), col);
            }
        }
        if let Some((hx, hy)) = viewport.hovered_pixel {
            let (c0, r0) = (hx.div_euclid(tw) * tw, hy.div_euclid(th) * th);
            if let Some(px) = brush.filter(|_| matches!(active_tool, ToolKind::Pencil | ToolKind::Line | ToolKind::Rect | ToolKind::BucketFill)) {
                for ty in 0..th {
                    for tx in 0..tw {
                        let (x, y) = (c0 + tx, r0 + ty);
                        let (ux, uy) = crate::canvas::tilemap::src_pixel(flags, tx as u32, ty as u32, tw as u32, th as u32);
                        let p = px[(uy as i32 * tw + ux as i32) as usize];
                        if p.a > 0 && x < doc_w as i32 && y < doc_h as i32 {
                            let r = Rect::new(sx(x), sy(y), sx(x + 1) - sx(x), sy(y + 1) - sy(y));
                            ui.buf.fill_rect(r, RgbaColor { a: (p.a as u32 * 3 / 4) as u8, ..p });
                        }
                    }
                }
            }
            let cell = Rect::new(sx(c0), sy(r0), sx(c0 + tw) - sx(c0), sy(r0 + th) - sy(r0));
            ui.buf.stroke_rect(cell, ui.theme().accent);
        }
        ui.buf.set_clip(prev_clip);
        return output;
    }

    // Pixel / brush hover reticle
    if let Some((hx, hy)) = hover_raw {
        let is_brush = matches!(active_tool, ToolKind::Pencil | ToolKind::Eraser | ToolKind::Shade);
        if is_brush && brush_circle && brush_size >= 3 {
            let offsets = brush_offsets(brush_size, true);
            for &(dx, dy) in &offsets {
                let px = hx + dx;
                let py = hy + dy;
                let rx = (canvas_x + px as f32 * zoom).floor() as i32;
                let ry = (canvas_y + py as f32 * zoom).floor() as i32;
                let rw = ((canvas_x + (px + 1) as f32 * zoom).floor() as i32 - rx).max(1);
                let rh = ((canvas_y + (py + 1) as f32 * zoom).floor() as i32 - ry).max(1);
                if !offsets.contains(&(dx, dy - 1)) {
                    ui.buf.fill_rect(Rect::new(rx, ry, rw, 1), th.accent);
                }
                if !offsets.contains(&(dx, dy + 1)) {
                    ui.buf.fill_rect(Rect::new(rx, ry + rh - 1, rw, 1), th.accent);
                }
                if !offsets.contains(&(dx - 1, dy)) {
                    ui.buf.fill_rect(Rect::new(rx, ry, 1, rh), th.accent);
                }
                if !offsets.contains(&(dx + 1, dy)) {
                    ui.buf.fill_rect(Rect::new(rx + rw - 1, ry, 1, rh), th.accent);
                }
            }
        } else {
            let (b0, b1) = if is_brush {
                brush_bounds(brush_size)
            } else {
                (0, 1)
            };
            let rx = (canvas_x + (hx + b0) as f32 * zoom).floor() as i32;
            let ry = (canvas_y + (hy + b0) as f32 * zoom).floor() as i32;
            let rw = ((canvas_x + (hx + b1) as f32 * zoom).floor() as i32 - rx).max(1);
            let rh = ((canvas_y + (hy + b1) as f32 * zoom).floor() as i32 - ry).max(1);
            let px_rect = Rect::new(rx, ry, rw, rh);
            ui.buf.stroke_rect(px_rect, th.accent);
        }
    }

    if active_tool == ToolKind::Text {
        if let Some(edit) = text_tool.edit.as_ref() {
            let object = &edit.object;
            let (bx, by, bw, bh) = object.bounds();
            let x0 = (canvas_x + bx as f32 * zoom).floor() as i32;
            let y0 = (canvas_y + by as f32 * zoom).floor() as i32;
            let x1 = (canvas_x + (bx + bw) as f32 * zoom).ceil() as i32;
            let y1 = (canvas_y + (by + bh) as f32 * zoom).ceil() as i32;
            if bw > 0 && bh > 0 {
                ui.buf.stroke_rect(Rect::new(x0, y0, x1 - x0, y1 - y0), th.accent);
            }
            if (ui.start_time.elapsed().as_millis() / 450) % 2 == 0 {
                let (cx, cy) = cursor_position(object, edit.cursor);
                let sx = (canvas_x + cx as f32 * zoom).floor() as i32;
                let sy = (canvas_y + cy as f32 * zoom).floor() as i32;
                let ex = (canvas_x + (cx + object.scale_length(1)) as f32 * zoom).ceil() as i32;
                let ey = (canvas_y + (cy + object.scale_length(object.glyph_height())) as f32 * zoom).ceil() as i32;
                ui.buf.fill_rect(Rect::new(sx, sy, (ex - sx).max(1), (ey - sy).max(1)), th.accent);
            }
        }
    }

    ui.buf.set_clip(prev_clip);
    output
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::canvas::StudioState;
    use crate::ui::pixui::{InputState, PixelBuffer};
    use crate::ui::skin::{COL_ACCENT_GOLD, SkinAtlas};

    struct TestHarness {
        buf: PixelBuffer,
        skin: SkinAtlas,
        input: InputState,
        focused_input: Option<&'static str>,
        active_slider: Option<&'static str>,
        shared_state: SharedStudioState,
        tool_ctrl: ToolController,
        text_tool: TextToolState,
        viewport: CanvasViewportState,
        cache: CanvasCache,
        avail_rect: Rect,
    }

    impl TestHarness {
        fn new(w: u32, h: u32) -> Self {
            let shared_state = StudioState::new_shared();
            {
                let mut guard = shared_state.lock().unwrap();
                guard.doc =
                    crate::canvas::CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT)
                        .unwrap();
            }
            let mut viewport = CanvasViewportState::default();
            viewport.show_grid = false;
            Self {
                buf: PixelBuffer::new(240, 200),
                skin: SkinAtlas::new(),
                input: InputState::default(),
                focused_input: None,
                active_slider: None,
                shared_state,
                tool_ctrl: ToolController::new(),
                text_tool: TextToolState::default(),
                viewport,
                cache: CanvasCache::new(),
                avail_rect: Rect::new(20, 20, 200, 160),
            }
        }

        fn render(&mut self, tool: ToolKind) -> CanvasViewOutput {
            let mut ui = PixUi {
                buf: &mut self.buf,
                skin: &self.skin,
                input: &self.input,
                focused_input: &mut self.focused_input,
                active_slider: &mut self.active_slider,
                tooltip: None,
                modal_blocking: false,
                start_time: Instant::now(),
                text: &mut crate::ui::pixui::TextEditState::default(),
            };
            show_canvas_view(
                &mut ui,
                self.avail_rect,
                &self.shared_state,
                &mut self.tool_ctrl,
                tool,
                &mut self.text_tool,
                &mut self.viewport,
                &mut self.cache,
            )
        }

        fn canvas_origin_and_zoom(&self) -> (f32, f32, f32) {
            let (doc_w, doc_h) = self.cache.last_dims();
            let zoom = self.viewport.zoom;
            let center_x = self.avail_rect.x as f32 + self.avail_rect.w as f32 * 0.5;
            let center_y = self.avail_rect.y as f32 + self.avail_rect.h as f32 * 0.5;
            let canvas_x =
                (center_x + self.viewport.pan.x - (doc_w as f32 * zoom) * 0.5).floor();
            let canvas_y =
                (center_y + self.viewport.pan.y - (doc_h as f32 * zoom) * 0.5).floor();
            (canvas_x, canvas_y, zoom)
        }

        fn cell_center(&self, px: i32, py: i32) -> (i32, i32) {
            let (cx, cy, zoom) = self.canvas_origin_and_zoom();
            (
                (cx + (px as f32 + 0.5) * zoom).floor() as i32,
                (cy + (py as f32 + 0.5) * zoom).floor() as i32,
            )
        }

        fn fb_pixel(&self, x: i32, y: i32) -> RgbaColor {
            let idx = ((y as u32 * self.buf.width + x as u32) * 4) as usize;
            RgbaColor::new(
                self.buf.pixels[idx],
                self.buf.pixels[idx + 1],
                self.buf.pixels[idx + 2],
                self.buf.pixels[idx + 3],
            )
        }
    }

    #[test]
    fn screen_to_pixel_maps_integer_cells_and_rejects_outside() {
        let zoom = 4.0;
        assert_eq!(
            screen_to_pixel(100.0, 50.0, 100.0, 50.0, zoom, 16, 16),
            Some((0, 0))
        );
        assert_eq!(
            screen_to_pixel(103.9, 53.9, 100.0, 50.0, zoom, 16, 16),
            Some((0, 0))
        );
        assert_eq!(
            screen_to_pixel(104.0, 54.0, 100.0, 50.0, zoom, 16, 16),
            Some((1, 1))
        );
        assert_eq!(
            screen_to_pixel(163.9, 113.9, 100.0, 50.0, zoom, 16, 16),
            Some((15, 15))
        );
        assert_eq!(
            screen_to_pixel(99.9, 50.0, 100.0, 50.0, zoom, 16, 16),
            None
        );
        assert_eq!(
            screen_to_pixel(164.0, 50.0, 100.0, 50.0, zoom, 16, 16),
            None
        );
        assert_eq!(
            screen_to_pixel(100.0, 114.0, 100.0, 50.0, zoom, 16, 16),
            None
        );
    }

    #[test]
    fn same_frame_visual_propagation_for_pencil_eraser_and_bucket() {
        let mut h = TestHarness::new(8, 8);
        // Initial render to fit viewport and establish geometry
        h.render(ToolKind::Pencil);

        let red = RgbaColor::rgb(220, 40, 60);
        let blue = RgbaColor::rgb(30, 90, 240);
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard.primary_color = red;
        }

        // 1. Pencil press at (2, 2) updates both StudioState and framebuffer on the same frame
        let (sx, sy) = h.cell_center(2, 2);
        h.input.mouse_x = sx;
        h.input.mouse_y = sy;
        h.input.left_pressed = true;
        h.input.left_down = true;
        h.render(ToolKind::Pencil);

        assert_eq!(h.shared_state.lock().unwrap().doc.get_pixel(2, 2), Some(red));
        assert_eq!(h.fb_pixel(sx, sy), red);

        // Drag pencil to (4, 2) on next frame
        h.input.left_pressed = false;
        let (sx2, sy2) = h.cell_center(4, 2);
        h.input.mouse_x = sx2;
        h.input.mouse_y = sy2;
        h.render(ToolKind::Pencil);

        let (sx_mid, sy_mid) = h.cell_center(3, 2);
        assert_eq!(h.fb_pixel(sx_mid, sy_mid), red);
        assert_eq!(h.fb_pixel(sx2, sy2), red);

        // Release
        h.input.left_down = false;
        h.render(ToolKind::Pencil);
        assert!(!h.tool_ctrl.is_stroke_active());

        // 2. Eraser press on (3, 2) restores checkerboard visually on the same frame
        h.input.mouse_x = sx_mid;
        h.input.mouse_y = sy_mid;
        h.input.left_pressed = true;
        h.input.left_down = true;
        h.render(ToolKind::Eraser);

        assert_eq!(
            h.shared_state.lock().unwrap().doc.get_pixel(3, 2),
            Some(RgbaColor::TRANSPARENT)
        );
        let erased_px = h.fb_pixel(sx_mid, sy_mid);
        assert_ne!(erased_px, red);
        assert!(
            erased_px == RgbaColor::new(192, 188, 200, 255)
                || erased_px == RgbaColor::new(144, 140, 154, 255)
        );

        h.input.left_pressed = false;
        h.input.left_down = false;
        h.render(ToolKind::Eraser);

        // 3. BucketFill at (0, 0) propagates visually on the same frame
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard.primary_color = blue;
        }
        let (bx, by) = h.cell_center(0, 0);
        h.input.mouse_x = bx;
        h.input.mouse_y = by;
        h.input.left_pressed = true;
        h.input.left_down = false;
        h.render(ToolKind::BucketFill);

        assert_eq!(h.shared_state.lock().unwrap().doc.get_pixel(0, 0), Some(blue));
        assert_eq!(h.fb_pixel(bx, by), blue);
        let (bx2, by2) = h.cell_center(7, 7);
        assert_eq!(h.fb_pixel(bx2, by2), blue);
    }

    #[test]
    fn same_frame_press_and_release_tap_commits_undoable_history() {
        let mut h = TestHarness::new(8, 8);
        h.render(ToolKind::Pencil);

        let green = RgbaColor::rgb(40, 210, 90);
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard.primary_color = green;
        }

        let (sx, sy) = h.cell_center(1, 1);
        h.input.mouse_x = sx;
        h.input.mouse_y = sy;
        // Both pressed and released before a single frame renders
        h.input.left_pressed = true;
        h.input.left_down = false;
        h.input.left_released = true;
        h.render(ToolKind::Pencil);

        assert_eq!(h.fb_pixel(sx, sy), green);
        assert!(!h.tool_ctrl.is_stroke_active());

        let mut guard = h.shared_state.lock().unwrap();
        assert_eq!(guard.doc.get_pixel(1, 1), Some(green));
        assert!(guard.history.can_undo());
        assert!(guard.undo());
        assert_eq!(guard.doc.get_pixel(1, 1), Some(RgbaColor::TRANSPARENT));
    }

    #[test]
    fn eyedropper_click_and_drag_and_outside_drag_rejection() {
        let mut h = TestHarness::new(8, 8);
        let c1 = RgbaColor::rgb(250, 100, 20);
        let c2 = RgbaColor::rgb(20, 180, 240);
        let initial = RgbaColor::rgb(10, 10, 10);
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard.primary_color = initial;
            guard.doc.set_pixel(1, 1, c1);
            guard.doc.set_pixel(2, 1, c2);
        }
        h.render(ToolKind::Eyedropper);

        // Press on (1, 1) -> samples c1
        let (x1, y1) = h.cell_center(1, 1);
        h.input.mouse_x = x1;
        h.input.mouse_y = y1;
        h.input.left_pressed = true;
        h.input.left_down = true;
        h.render(ToolKind::Eyedropper);
        assert_eq!(h.shared_state.lock().unwrap().primary_color, c1);

        // Drag to (2, 1) -> samples c2
        h.input.left_pressed = false;
        let (x2, y2) = h.cell_center(2, 1);
        h.input.mouse_x = x2;
        h.input.mouse_y = y2;
        h.render(ToolKind::Eyedropper);
        assert_eq!(h.shared_state.lock().unwrap().primary_color, c2);

        // Release
        h.input.left_down = false;
        h.render(ToolKind::Eyedropper);

        // Press outside avail_rect (panel area) then drag onto (1, 1) -> must NOT sample
        h.input.mouse_x = 5;
        h.input.mouse_y = 5;
        h.input.left_pressed = true;
        h.input.left_down = true;
        h.render(ToolKind::Eyedropper);

        h.input.left_pressed = false;
        h.input.mouse_x = x1;
        h.input.mouse_y = y1;
        h.render(ToolKind::Eyedropper);
        assert_eq!(h.shared_state.lock().unwrap().primary_color, c2);

        h.input.left_down = false;
        h.render(ToolKind::Eyedropper);

        // Press inside avail_rect but outside canvas pixels, then drag onto (1, 1) -> must NOT sample
        h.input.mouse_x = h.avail_rect.x + 1;
        h.input.mouse_y = h.avail_rect.y + 1;
        h.input.left_pressed = true;
        h.input.left_down = true;
        h.render(ToolKind::Eyedropper);

        h.input.left_pressed = false;
        h.input.mouse_x = x1;
        h.input.mouse_y = y1;
        h.render(ToolKind::Eyedropper);
        assert_eq!(h.shared_state.lock().unwrap().primary_color, c2);
    }

    #[test]
    fn dimension_change_triggers_reset_view_and_fit() {
        let mut h = TestHarness::new(16, 16);
        h.render(ToolKind::Pencil);
        let zoom_16 = h.viewport.zoom;

        // Mutate pan and zoom away from fitted view
        h.viewport.pan = Vec2::new(45.0, -30.0);
        h.viewport.zoom = 1.0;
        h.viewport.needs_fit = false;

        // Resize document to 4x4
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard
                .apply_create_canvas(4, 4, RgbaColor::TRANSPARENT, false)
                .unwrap();
        }
        h.render(ToolKind::Pencil);

        assert_eq!(h.viewport.pan.x, 0.0);
        assert_eq!(h.viewport.pan.y, 0.0);
        assert!(!h.viewport.needs_fit);
        assert!(h.viewport.zoom > zoom_16);
        assert_eq!(h.cache.last_dims(), (4, 4));
    }

    #[test]
    fn semi_transparent_pixel_blends_over_checkerboard() {
        let mut h = TestHarness::new(4, 4);
        let semi = RgbaColor::new(200, 40, 80, 128);
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard.doc.set_pixel(0, 0, semi);
        }
        h.render(ToolKind::Pencil);

        let (cx, cy, _) = h.canvas_origin_and_zoom();
        // Top-left subpixel of cell (0, 0) sits on light checkerboard (192, 188, 200)
        let got = h.fb_pixel(cx as i32 + 1, cy as i32 + 1);
        let a = 128u32;
        let inv = 255 - a;
        let expected = RgbaColor::new(
            ((200 * a + 192 * inv) / 255) as u8,
            ((40 * a + 188 * inv) / 255) as u8,
            ((80 * a + 200 * inv) / 255) as u8,
            255,
        );
        assert_eq!(got, expected);
    }

    #[test]
    fn grid_and_reticle_render_when_enabled() {
        let mut h = TestHarness::new(4, 4);
        {
            let mut guard = h.shared_state.lock().unwrap();
            guard.doc.fill_rect(0, 0, 4, 4, RgbaColor::WHITE);
        }
        h.viewport.show_grid = true;
        // Hover pixel (1, 1)
        h.render(ToolKind::Pencil);
        let (hx, hy) = h.cell_center(1, 1);
        h.input.mouse_x = hx;
        h.input.mouse_y = hy;
        h.render(ToolKind::Pencil);

        assert_eq!(h.viewport.hovered_pixel, Some((1, 1)));

        let (cx, cy, zoom) = h.canvas_origin_and_zoom();
        let rx = (cx + 1.0 * zoom).floor() as i32;
        let ry = (cy + 1.0 * zoom).floor() as i32;
        assert_eq!(h.fb_pixel(rx, ry), COL_ACCENT_GOLD);

        let gx = (cx + 3.0 * zoom).floor() as i32;
        let gy = (cy + 0.5 * zoom).floor() as i32;
        assert_ne!(h.fb_pixel(gx, gy), RgbaColor::WHITE);

        h.viewport.show_grid = false;
        h.render(ToolKind::Pencil);
        assert_eq!(h.fb_pixel(gx, gy), RgbaColor::WHITE);
    }
}
