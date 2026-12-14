//! GUI dialogs for Sprite > Outline... and Sprite > Auto-Shade..., reusing the
//! same algorithms as the MCP `outline` and `shade` tools.

use crate::canvas::draw::{outline, remap_to_palette, shade, ShadeOptions};
use crate::canvas::{parse_hex_color, RgbaColor, SharedStudioState};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

// ---------------- Outline modal ----------------

#[derive(Clone, Debug)]
pub struct OutlineModalState {
    pub open: bool,
    pub hex_input: String,
    /// True = draw on transparent pixels touching the shape; false = recolor edges.
    pub outside: bool,
    /// True = 8-way (fills corners); false = 4-way (clean pixel-art edges).
    pub diagonal: bool,
    pub all_frames: bool,
    pub error: Option<String>,
}

impl Default for OutlineModalState {
    fn default() -> Self {
        Self {
            open: false,
            hex_input: "#1a1c2c".to_string(),
            outside: true,
            diagonal: false,
            all_frames: false,
            error: None,
        }
    }
}

impl OutlineModalState {
    pub fn open_with(&mut self, primary: RgbaColor) {
        self.open = true;
        self.hex_input = primary.to_hex();
        self.error = None;
    }

    pub fn owns_focus(id: &'static str) -> bool {
        id == "outline_hex"
    }
}

/// Returns `Some(Ok(msg) | Err(msg))` when the user applies an outline.
pub fn show_outline_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    st: &mut OutlineModalState,
) -> Option<Result<String, String>> {
    if !st.open {
        return None;
    }

    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 232;
    let mh = 148;
    let mx = (ui.buf.width as i32 - mw) / 2;
    let my = (ui.buf.height as i32 - mh) / 2;
    let win = Rect::new(mx, my, mw, mh);

    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "OUTLINE");
    if ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    ) {
        *ui.focused_input = None;
        st.open = false;
        return None;
    }

    let th = ui.theme();
    let left = win.x + 8;
    let mut y = title_r.bottom() + 8;

    // Color hex + swatch
    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Color:", th.text);
    ui.text_input("outline_hex", Rect::new(left + 44, y, 76, 15), &mut st.hex_input, "#1a1c2c", 9);
    let parsed = parse_hex_color(st.hex_input.trim()).ok();
    let sw = Rect::new(left + 124, y, 18, 15);
    ui.buf.fill_rect(sw, RgbaColor::new(16, 16, 22, 255));
    if let Some(c) = parsed {
        ui.buf.fill_rect(sw.inset(1), c);
    }
    y += 22;

    // Placement: Outside / Inside
    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Place:", th.text);
    if ui.button(Rect::new(left + 44, y, 56, 15), "Outside", None, st.outside, true, Some("Draw around opaque pixels")) {
        st.outside = true;
    }
    if ui.button(Rect::new(left + 104, y, 52, 15), "Inside", None, !st.outside, true, Some("Recolor shape edge pixels")) {
        st.outside = false;
    }
    y += 20;

    // Corners: 4-way / 8-way
    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Edges:", th.text);
    if ui.button(Rect::new(left + 44, y, 56, 15), "4-Way", None, !st.diagonal, true, Some("Clean pixel-art edges (no corner blobs)")) {
        st.diagonal = false;
    }
    if ui.button(Rect::new(left + 104, y, 52, 15), "8-Way", None, st.diagonal, true, Some("Include diagonal corners")) {
        st.diagonal = true;
    }
    y += 20;

    // Scope: Active frame / All frames
    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Scope:", th.text);
    if ui.button(Rect::new(left + 44, y, 64, 15), "This Frame", None, !st.all_frames, true, None) {
        st.all_frames = false;
    }
    if ui.button(Rect::new(left + 112, y, 62, 15), "All Frames", None, st.all_frames, true, None) {
        st.all_frames = true;
    }
    y += 19;

    if let Some(err) = &st.error {
        ui.buf.draw_text(left, y, err, th.status_err);
    }

    let enter = ui.input.key_pressed(SimpleKey::Enter)
        && ui.focused_input.map_or(true, OutlineModalState::owns_focus);
    let btn_y = win.bottom() - 22;
    let apply_w = measure_text("Apply") + 18;
    let cancel_w = measure_text("Cancel") + 16;

    if ui.button(Rect::new(left, btn_y, apply_w, 16), "Apply", None, true, true, Some("Apply outline (Enter)")) || enter {
        let color = match parse_hex_color(st.hex_input.trim()) {
            Ok(c) => c,
            Err(e) => {
                st.error = Some(e);
                return None;
            }
        };
        let mut g = shared_state.lock().expect("studio state lock");
        if g.doc.is_tile_layer() {
            st.error = Some("Cannot outline a tilemap layer".to_string());
            return None;
        }
        if g.doc.active_layer_ref().locked {
            st.error = Some("Active layer is locked".to_string());
            return None;
        }
        let snap = g.doc.clone();
        let saved_frame = g.doc.active_frame;
        let frame_count = g.doc.frames.len();
        let mut changed = 0u32;
        if st.all_frames {
            for f in 0..frame_count {
                g.doc.active_frame = f;
                changed += outline(&mut g.doc, color, st.outside, st.diagonal);
            }
            g.doc.active_frame = saved_frame;
        } else {
            changed += outline(&mut g.doc, color, st.outside, st.diagonal);
        }
        if changed > 0 {
            g.history.push(snap);
            g.revision += 1;
        }
        *ui.focused_input = None;
        st.open = false;
        return Some(Ok(format!("Outlined {} px", changed)));
    }

    if ui.button(Rect::new(left + apply_w + 6, btn_y, cancel_w, 16), "Cancel", None, false, true, None) {
        *ui.focused_input = None;
        st.open = false;
    }

    None
}

// ---------------- Auto-Shade modal ----------------

#[derive(Clone, Debug)]
pub struct ShadeModalState {
    pub open: bool,
    /// Light direction `(lx, ly)` in `{-1, 0, 1}` (default `(-1, -1)` = top-left).
    pub light: (i32, i32),
    /// Shadow band width in pixels (1..=4).
    pub width: u32,
    pub highlight: bool,
    pub all_frames: bool,
    pub error: Option<String>,
}

impl Default for ShadeModalState {
    fn default() -> Self {
        Self {
            open: false,
            light: (-1, -1),
            width: 1,
            highlight: true,
            all_frames: false,
            error: None,
        }
    }
}

impl ShadeModalState {
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.error = None;
    }
}

/// Returns `Some(Ok(msg) | Err(msg))` when the user applies auto-shading.
pub fn show_shade_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    st: &mut ShadeModalState,
) -> Option<Result<String, String>> {
    if !st.open {
        return None;
    }

    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 236;
    let mh = 166;
    let mx = (ui.buf.width as i32 - mw) / 2;
    let my = (ui.buf.height as i32 - mh) / 2;
    let win = Rect::new(mx, my, mw, mh);

    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "AUTO-SHADE");
    if ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    ) {
        st.open = false;
        return None;
    }

    let th = ui.theme();
    let left = win.x + 8;
    let top = title_r.bottom() + 8;

    // Left column: 3x3 Light direction compass
    ui.buf.draw_text(left, top, "Light:", th.text);
    let dirs: [((i32, i32), &str); 9] = [
        ((-1, -1), "TL"), ((0, -1), "T"), ((1, -1), "TR"),
        ((-1,  0), "L"),  ((0,  0), "*"), ((1,  0), "R"),
        ((-1,  1), "BL"), ((0,  1), "B"), ((1,  1), "BR"),
    ];
    let cell = 20;
    let gap = 2;
    for (i, &(dir, lbl)) in dirs.iter().enumerate() {
        let cx = left + (i as i32 % 3) * (cell + gap);
        let cy = top + 12 + (i as i32 / 3) * (cell + gap);
        let is_center = dir == (0, 0);
        if ui.button(
            Rect::new(cx, cy, cell, cell),
            lbl,
            None,
            !is_center && st.light == dir,
            !is_center,
            if is_center { None } else { Some("Direction the light comes from") },
        ) {
            st.light = dir;
        }
    }

    // Right column: Width, Highlight, Scope
    let rx = left + 76;
    let mut ry = top;
    ui.buf.draw_text(rx, ry, "Shadow width:", th.text);
    ry += 12;
    for w in 1u32..=4 {
        let lbl = format!("{}px", w);
        if ui.button(
            Rect::new(rx + (w as i32 - 1) * 34, ry, 31, 15),
            &lbl,
            None,
            st.width == w,
            true,
            Some("Shadow thickness in pixels"),
        ) {
            st.width = w;
        }
    }
    ry += 22;

    if ui.button(
        Rect::new(rx, ry, 134, 16),
        if st.highlight { "[x] Rim Highlights" } else { "[ ] Rim Highlights" },
        None,
        st.highlight,
        true,
        Some("Add 1px lighter highlight on edges facing the light"),
    ) {
        st.highlight = !st.highlight;
    }
    ry += 21;

    if ui.button(Rect::new(rx, ry, 64, 15), "This Frame", None, !st.all_frames, true, None) {
        st.all_frames = false;
    }
    if ui.button(Rect::new(rx + 68, ry, 66, 15), "All Frames", None, st.all_frames, true, None) {
        st.all_frames = true;
    }

    if let Some(err) = &st.error {
        ui.buf.draw_text(left, win.bottom() - 36, err, th.status_err);
    }

    let enter = ui.input.key_pressed(SimpleKey::Enter) && ui.focused_input.is_none();
    let btn_y = win.bottom() - 22;
    let apply_w = measure_text("Shade") + 18;
    let cancel_w = measure_text("Cancel") + 16;

    if ui.button(Rect::new(left, btn_y, apply_w, 16), "Shade", None, true, true, Some("Apply directional shading (Enter)")) || enter {
        let mut g = shared_state.lock().expect("studio state lock");
        if g.doc.is_tile_layer() {
            st.error = Some("Cannot shade a tilemap layer".to_string());
            return None;
        }
        if g.doc.active_layer_ref().locked {
            st.error = Some("Active layer is locked".to_string());
            return None;
        }
        let snap = g.doc.clone();
        let saved_frame = g.doc.active_frame;
        let frame_count = g.doc.frames.len();
        let opts = ShadeOptions {
            light: st.light,
            width: st.width,
            highlight: st.highlight,
            only: None,
            skip: Vec::new(),
        };
        let mut changed = 0u32;
        if st.all_frames {
            for f in 0..frame_count {
                g.doc.active_frame = f;
                changed += shade(&mut g.doc, &opts).changed;
            }
            g.doc.active_frame = saved_frame;
        } else {
            changed += shade(&mut g.doc, &opts).changed;
        }
        if changed > 0 {
            g.history.push(snap);
            g.revision += 1;
        }
        st.open = false;
        return Some(Ok(format!("Shaded {} px", changed)));
    }

    if ui.button(Rect::new(left + apply_w + 6, btn_y, cancel_w, 16), "Cancel", None, false, true, None) {
        st.open = false;
    }

    None
}

// ---------------- Remap to Palette modal ----------------

#[derive(Clone, Debug)]
pub struct RemapPaletteModalState {
    pub open: bool,
    pub dither: bool,
    pub all_layers: bool,
    pub all_frames: bool,
    pub error: Option<String>,
}

impl Default for RemapPaletteModalState {
    fn default() -> Self {
        Self {
            open: false,
            dither: true,
            all_layers: true,
            all_frames: false,
            error: None,
        }
    }
}

impl RemapPaletteModalState {
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.error = None;
    }
}

/// Returns `Some(Ok(msg) | Err(msg))` when the user remaps the sprite to the active palette.
pub fn show_remap_palette_modal(
    ui: &mut PixUi<'_>,
    shared_state: &SharedStudioState,
    st: &mut RemapPaletteModalState,
) -> Option<Result<String, String>> {
    if !st.open {
        return None;
    }

    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 236;
    let mh = 138;
    let mx = (ui.buf.width as i32 - mw) / 2;
    let my = (ui.buf.height as i32 - mh) / 2;
    let win = Rect::new(mx, my, mw, mh);

    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "REMAP TO PALETTE");
    if ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    ) {
        st.open = false;
        return None;
    }

    let th = ui.theme();
    let left = win.x + 8;
    let mut y = title_r.bottom() + 8;

    let pal_len = shared_state
        .lock()
        .expect("studio state lock")
        .doc
        .palette
        .colors
        .len();
    ui.buf.draw_text(
        left,
        y,
        &format!("Snap pixels to active palette ({} colors)", pal_len),
        th.text_dim,
    );
    y += GLYPH_H + 8;

    if ui.button(
        Rect::new(left, y, 166, 16),
        if st.dither { "[x] 4x4 Bayer Dithering" } else { "[ ] 4x4 Bayer Dithering" },
        None,
        st.dither,
        true,
        Some("Use ordered 4x4 Bayer dithering for smoother transitions"),
    ) {
        st.dither = !st.dither;
    }
    y += 20;

    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Layers:", th.text);
    if ui.button(Rect::new(left + 48, y, 64, 15), "This Layer", None, !st.all_layers, true, None) {
        st.all_layers = false;
    }
    if ui.button(Rect::new(left + 116, y, 64, 15), "All Layers", None, st.all_layers, true, None) {
        st.all_layers = true;
    }
    y += 19;

    ui.buf.draw_text(left, y + (15 - GLYPH_H) / 2, "Frames:", th.text);
    if ui.button(Rect::new(left + 48, y, 64, 15), "This Frame", None, !st.all_frames, true, None) {
        st.all_frames = false;
    }
    if ui.button(Rect::new(left + 116, y, 64, 15), "All Frames", None, st.all_frames, true, None) {
        st.all_frames = true;
    }

    if let Some(err) = &st.error {
        ui.buf.draw_text(left, win.bottom() - 36, err, th.status_err);
    }

    let enter = ui.input.key_pressed(SimpleKey::Enter) && ui.focused_input.is_none();
    let btn_y = win.bottom() - 22;
    let apply_w = measure_text("Remap") + 18;
    let cancel_w = measure_text("Cancel") + 16;

    if ui.button(Rect::new(left, btn_y, apply_w, 16), "Remap", None, true, true, Some("Remap to active palette (Enter)")) || enter {
        let mut g = shared_state.lock().expect("studio state lock");
        let snap = g.doc.clone();
        match remap_to_palette(&mut g.doc, st.dither, st.all_layers, st.all_frames) {
            Ok(changed) => {
                if changed > 0 {
                    g.history.push(snap);
                    g.revision += 1;
                }
                st.open = false;
                return Some(Ok(format!("Remapped {} px to palette", changed)));
            }
            Err(e) => {
                st.error = Some(e);
                return None;
            }
        }
    }

    if ui.button(Rect::new(left + apply_w + 6, btn_y, cancel_w, 16), "Cancel", None, false, true, None) {
        st.open = false;
    }

    None
}
