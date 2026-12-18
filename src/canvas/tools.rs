use super::document::CanvasDocument;
use super::draw;
use super::gradient;
use super::palette::RgbaColor;
use super::selection::{self, Clip, SelectOp, Selection};
use super::StudioState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Pencil,
    Eraser,
    Eyedropper,
    BucketFill,
    Line,
    Rect,
    Ellipse,
    Select,
    Move,
    /// Steps pixels one shade darker along the palette ramp (Shift: lighter).
    Shade,
    /// Selects pixels of the clicked color (connected, or all with contiguous off).
    MagicWand,
    /// Freehand selection: drag a loop, the pixels inside are selected.
    Lasso,
    /// Drag a line to fill the selection (or the same-color region under the
    /// start point) with a primary-to-secondary gradient.
    Gradient,
    /// Place and edit crisp bitmap text on a text layer.
    Text,
}

impl ToolKind {
    /// Tools that change pixels (and so respect layer locks).
    pub fn edits_pixels(self) -> bool {
        !matches!(self, ToolKind::Eyedropper | ToolKind::Select | ToolKind::MagicWand | ToolKind::Lasso | ToolKind::Text)
    }

    pub fn is_shape(self) -> bool {
        matches!(self, ToolKind::Line | ToolKind::Rect | ToolKind::Ellipse)
    }
}

pub fn bresenham_line(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let mut points = Vec::new();
    let dx = (x1 as i64 - x0 as i64).abs();
    let dy = -(y1 as i64 - y0 as i64).abs();
    let sx: i64 = if x0 < x1 { 1 } else { -1 };
    let sy: i64 = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut cx = x0 as i64;
    let mut cy = y0 as i64;
    let tx = x1 as i64;
    let ty = y1 as i64;

    loop {
        points.push((cx as i32, cy as i32));
        if cx == tx && cy == ty {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if cx == tx {
                break;
            }
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            if cy == ty {
                break;
            }
            err += dx;
            cy += sy;
        }
    }

    points
}

/// Offset range `(min, max_exclusive)` for a square brush of `size` (1..=8) centered on `(0, 0)`.
pub fn brush_bounds(size: u32) -> (i32, i32) {
    let s = size.clamp(1, 8) as i32;
    let start = -((s - 1) / 2);
    (start, start + s)
}

/// Pixel offsets `(dx, dy)` covered by a brush of `size` (1..=8), square or circular.
pub fn brush_offsets(size: u32, circle: bool) -> Vec<(i32, i32)> {
    let s = size.clamp(1, 8);
    let (b0, b1) = brush_bounds(s);
    let mut out = Vec::with_capacity((s * s) as usize);
    if !circle || s <= 2 {
        for dy in b0..b1 {
            for dx in b0..b1 {
                out.push((dx, dy));
            }
        }
        return out;
    }
    let center = (b0 + b1 - 1) as f32 * 0.5;
    let r = s as f32 * 0.5;
    let r2 = r * r - 0.35;
    for dy in b0..b1 {
        for dx in b0..b1 {
            let fx = dx as f32 - center;
            let fy = dy as f32 - center;
            if fx * fx + fy * fy <= r2 {
                out.push((dx, dy));
            }
        }
    }
    out
}

/// The pixel (wrapped into the canvas in tiled mode) plus its mirror images
/// when symmetry is on (no duplicates).
pub fn mirrored_points(state: &StudioState, x: i32, y: i32) -> Vec<(i32, i32)> {
    let (w, h) = (state.doc.width as i32, state.doc.height as i32);
    let (x, y) = state.wrap_point(x, y);
    let mut pts = vec![(x, y)];
    if state.mirror_x {
        pts.push((w - 1 - x, y));
    }
    if state.mirror_y {
        let n = pts.len();
        for i in 0..n {
            pts.push((pts[i].0, h - 1 - pts[i].1));
        }
    }
    pts.sort_unstable();
    pts.dedup();
    pts
}

/// Copy every pixel a shape changed to its mirror positions.
fn mirror_changes(state: &mut StudioState, base: &[RgbaColor]) {
    if !state.mirror_x && !state.mirror_y {
        return;
    }
    let w = state.doc.width as i32;
    let changed: Vec<(i32, i32, RgbaColor)> = state
        .doc
        .active_layer_ref()
        .pixels
        .iter()
        .enumerate()
        .filter(|(i, p)| base.get(*i) != Some(p))
        .map(|(i, p)| ((i as i32) % w, (i as i32) / w, *p))
        .collect();
    for (x, y, c) in changed {
        for (mx, my) in mirrored_points(state, x, y) {
            if (mx, my) != (x, y) {
                state.doc.set_pixel(mx, my, c);
            }
        }
    }
}

pub fn sample_eyedropper(state: &mut StudioState, x: i32, y: i32) -> Option<RgbaColor> {
    let (x, y) = state.wrap_point(x, y);
    let composited = state.doc.composite_pixel(state.doc.active_frame, x, y)?;
    let sampled = if composited.a > 0 {
        composited
    } else {
        state.doc.get_pixel(x, y)?
    };
    if sampled.a > 0 {
        state.primary_color = sampled;
    }
    Some(sampled)
}

/// Tilemap layers: pick up the tile under the cursor as the brush.
pub fn pick_tile(state: &mut StudioState, x: i32, y: i32) {
    use super::tilemap::{tile_id, FLAGS};
    if let Some((_, _, cell)) = state.doc.tile_at(x, y) {
        let id = tile_id(cell);
        if id > 0 {
            let terrain = state.doc.tileset.as_ref().and_then(|t| t.terrain_of(cell));
            if (id, cell & FLAGS, terrain) != (state.active_tile, state.tile_flags, state.active_terrain) {
                state.active_tile = id;
                state.tile_flags = cell & FLAGS;
                state.active_terrain = terrain;
                state.revision += 1;
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ToolController {
    pub stroke_snapshot: Option<CanvasDocument>,
    pub stroke_revision: u64,
    pub last_point: Option<(i32, i32)>,
    pub stroke_modified: bool,
    /// Modifier keys for the current drag (set by the canvas view).
    /// Shift: straight 45° lines, squares and circles. Ctrl: filled shapes.
    pub shift: bool,
    pub ctrl: bool,
    /// Where the drag started, in canvas pixels.
    start: Option<(i32, i32)>,
    /// Active layer pixels when the drag started (shapes and move redraw from it).
    layer_base: Option<Vec<RgbaColor>>,
    /// Move tool: the lifted pixels and where they came from.
    lifted: Option<(Selection, Clip)>,
    had_selection: bool,
    /// Select tool drag in progress.
    selecting: bool,
    /// Shade brush: pixels already shaded in this stroke (each changes once per drag).
    shaded: std::collections::HashSet<(i32, i32)>,
    /// Pixel-perfect pencil: points drawn in the current stroke.
    pp_points: Vec<(i32, i32)>,
    /// Selection tools: the selection before this drag, and how the new
    /// one combines with it (Shift adds, Ctrl subtracts).
    sel_base: Option<Selection>,
    sel_op: SelectOp,
    /// Lasso drag: the pixels the path went through.
    lasso: Vec<(i32, i32)>,
    /// Gradient tool: the pixels this drag may paint.
    gradient_mask: Option<Vec<bool>>,
}

impl ToolController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_stroke_active(&self) -> bool {
        self.stroke_snapshot.is_some() || self.selecting
    }

    pub fn abort_stroke(&mut self) {
        self.stroke_snapshot = None;
        self.stroke_revision = 0;
        self.last_point = None;
        self.stroke_modified = false;
        self.start = None;
        self.layer_base = None;
        self.lifted = None;
        self.selecting = false;
        self.shaded.clear();
        self.pp_points.clear();
        self.sel_base = None;
        self.lasso.clear();
        self.gradient_mask = None;
    }

    /// The lasso path being drawn, for the canvas preview.
    pub fn lasso_path(&self) -> &[(i32, i32)] {
        &self.lasso
    }

    pub fn begin_stroke(
        &mut self,
        state: &mut StudioState,
        tool: ToolKind,
        x: i32,
        y: i32,
    ) -> bool {
        if state.doc.active_layer_ref().text.is_some() && tool != ToolKind::Text {
            return false;
        }
        if tool.edits_pixels() && state.doc.active_layer_ref().locked {
            return false;
        }
        if state.doc.is_tile_layer() && !matches!(tool, ToolKind::Select | ToolKind::Lasso) {
            return self.tile_begin(state, tool, x, y);
        }
        match tool {
            ToolKind::Eyedropper => {
                sample_eyedropper(state, x, y);
                false
            }
            ToolKind::Select | ToolKind::Lasso => {
                self.selecting = true;
                self.start = Some((x, y));
                self.last_point = Some((x, y));
                self.sel_base = state.selection.clone();
                self.sel_op = SelectOp::from_modifiers(self.shift, self.ctrl);
                self.lasso.clear();
                if tool == ToolKind::Lasso {
                    self.lasso.push((x, y));
                }
                false
            }
            ToolKind::MagicWand => {
                let op = SelectOp::from_modifiers(self.shift, self.ctrl);
                let picked = selection::magic_wand(&state.doc, x, y, state.wand_contiguous);
                state.selection = Selection::combine(state.selection.as_ref(), picked, op);
                state.revision += 1;
                false
            }
            ToolKind::BucketFill => {
                let (x, y) = state.wrap_point(x, y);
                let snapshot = state.doc.clone();
                let base = state.doc.active_layer_ref().pixels.clone();
                if state.selection.as_ref().map_or(false, |s| !s.contains(x, y)) {
                    return false;
                }
                let Some(target) = state.doc.get_pixel(x, y) else {
                    return false;
                };
                if state.alpha_lock && target.a == 0 {
                    return false;
                }
                let count = if state.bucket_contiguous {
                    state.doc.flood_fill(x, y, state.primary_color).unwrap_or(0)
                } else {
                    let fill = state.doc.constrain(state.primary_color);
                    if target == fill {
                        0
                    } else {
                        let w = state.doc.width as usize;
                        let mut changed = 0u32;
                        let layer = state.doc.active_layer_mut();
                        for (idx, px) in layer.pixels.iter_mut().enumerate() {
                            let gx = (idx % w) as i32;
                            let gy = (idx / w) as i32;
                            if *px == target && state.selection.as_ref().map_or(true, |s| s.contains(gx, gy)) {
                                *px = fill;
                                changed += 1;
                            }
                        }
                        changed
                    }
                };
                if count > 0 {
                    restore_outside_selection(state, &base);
                    state.history.push(snapshot);
                    state.revision += 1;
                    return true;
                }
                false
            }
            ToolKind::Pencil | ToolKind::Eraser => {
                let color = if tool == ToolKind::Pencil {
                    state.primary_color
                } else {
                    RgbaColor::TRANSPARENT
                };
                self.stroke_snapshot = Some(state.doc.clone());
                self.stroke_revision = state.revision;
                self.last_point = Some((x, y));
                self.stroke_modified = false;
                self.pp_points.clear();
                self.layer_base = if tool == ToolKind::Pencil && state.pixel_perfect && state.brush_size == 1 {
                    self.pp_points.push((x, y));
                    Some(state.doc.active_layer_ref().pixels.clone())
                } else {
                    None
                };

                if self.put_pixel(state, x, y, color) {
                    self.stroke_modified = true;
                    state.revision += 1;
                    self.stroke_revision = state.revision;
                    return true;
                }
                false
            }
            ToolKind::Shade => {
                self.stroke_snapshot = Some(state.doc.clone());
                self.stroke_revision = state.revision;
                self.last_point = Some((x, y));
                self.stroke_modified = false;
                self.shaded.clear();
                if self.shade_at(state, x, y) {
                    self.stroke_modified = true;
                    state.revision += 1;
                    self.stroke_revision = state.revision;
                    return true;
                }
                false
            }
            ToolKind::Line | ToolKind::Rect | ToolKind::Ellipse | ToolKind::Move => {
                self.stroke_snapshot = Some(state.doc.clone());
                self.stroke_revision = state.revision;
                self.stroke_modified = false;
                self.start = Some((x, y));
                self.last_point = Some((x, y));
                self.layer_base = Some(state.doc.active_layer_ref().pixels.clone());
                if tool == ToolKind::Move {
                    self.had_selection = state.selection.is_some();
                    let sel = state.selection.clone().unwrap_or_else(|| Selection::all(&state.doc));
                    self.lifted = selection::copy_region(&state.doc, &sel).map(|c| {
                        let s = sel.clamped(state.doc.width, state.doc.height).unwrap_or_else(|| sel.clone());
                        (s, c)
                    });
                }
                self.redraw_from_base(state, tool, x, y)
            }
            ToolKind::Gradient => {
                let mask = gradient::region_mask(&state.doc, state.selection.clone(), x, y);
                if !mask.contains(&true) {
                    return false;
                }
                self.stroke_snapshot = Some(state.doc.clone());
                self.stroke_revision = state.revision;
                self.stroke_modified = false;
                self.start = Some((x, y));
                self.last_point = Some((x, y));
                self.layer_base = Some(state.doc.active_layer_ref().pixels.clone());
                self.gradient_mask = Some(mask);
                self.redraw_gradient(state, x, y)
            }
            ToolKind::Text => false,
        }
    }

    pub fn continue_stroke(
        &mut self,
        state: &mut StudioState,
        tool: ToolKind,
        x: i32,
        y: i32,
    ) -> bool {
        if tool == ToolKind::Eyedropper {
            if state.doc.is_tile_layer() {
                pick_tile(state, x, y);
            } else {
                sample_eyedropper(state, x, y);
            }
            return false;
        }
        if tool == ToolKind::Select {
            if let Some(start) = self.start.filter(|_| self.selecting) {
                if Some((x, y)) != self.last_point {
                    self.last_point = Some((x, y));
                    let (w, h) = (state.doc.width as i32, state.doc.height as i32);
                    let clamp = |(px, py): (i32, i32)| (px.clamp(0, w - 1), py.clamp(0, h - 1));
                    let rect = Selection::from_corners(clamp(start), clamp((x, y)));
                    state.selection = Selection::combine(self.sel_base.as_ref(), Some(rect), self.sel_op);
                    return true;
                }
            }
            return false;
        }
        if tool == ToolKind::Lasso {
            if self.selecting && Some((x, y)) != self.last_point {
                self.last_point = Some((x, y));
                self.lasso.push((x, y));
                return true;
            }
            return false;
        }
        if tool == ToolKind::MagicWand {
            return false;
        }
        if state.doc.is_tile_layer() {
            return self.tile_continue(state, tool, x, y);
        }
        if tool == ToolKind::BucketFill || self.stroke_snapshot.is_none() {
            return false;
        }

        // Abort active drag if an external mutation (e.g. MCP) changed revision mid-stroke.
        if state.revision != self.stroke_revision {
            self.abort_stroke();
            return false;
        }

        if tool == ToolKind::Gradient {
            if Some((x, y)) == self.last_point {
                return false;
            }
            self.last_point = Some((x, y));
            return self.redraw_gradient(state, x, y);
        }

        if tool.is_shape() || tool == ToolKind::Move {
            if Some((x, y)) == self.last_point {
                return false;
            }
            self.last_point = Some((x, y));
            return self.redraw_from_base(state, tool, x, y);
        }

        let color = if tool == ToolKind::Pencil {
            state.primary_color
        } else {
            RgbaColor::TRANSPARENT
        };

        let (x0, y0) = self.last_point.unwrap_or((x, y));
        let points = bresenham_line(x0, y0, x, y);
        let mut step_modified = false;

        if tool == ToolKind::Shade {
            for (px, py) in points {
                if self.shade_at(state, px, py) {
                    self.stroke_modified = true;
                    step_modified = true;
                }
            }
            if step_modified {
                state.revision += 1;
                self.stroke_revision = state.revision;
            }
            self.last_point = Some((x, y));
            return step_modified;
        }

        for (px, py) in points {
            if tool == ToolKind::Pencil && state.pixel_perfect && state.brush_size == 1 {
                if self.pp_points.last().copied() != Some((px, py)) {
                    self.pp_points.push((px, py));
                    if self.pp_points.len() >= 3 {
                        let n = self.pp_points.len();
                        let a = self.pp_points[n - 3];
                        let b = self.pp_points[n - 2];
                        let c = self.pp_points[n - 1];
                        let is_l_corner = (a.0 != c.0 && a.1 != c.1)
                            && ((a.0 == b.0 && b.1 == c.1) || (a.1 == b.1 && b.0 == c.0));
                        if is_l_corner {
                            self.pp_points.remove(n - 2);
                            if let Some(base) = self.layer_base.as_ref() {
                                let w = state.doc.width as i32;
                                let h = state.doc.height as i32;
                                for (mx, my) in mirrored_points(state, b.0, b.1) {
                                    if mx >= 0 && my >= 0 && mx < w && my < h {
                                        let orig = base[(my * w + mx) as usize];
                                        if state.doc.set_pixel(mx, my, orig) {
                                            step_modified = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if self.put_pixel(state, px, py, color) {
                self.stroke_modified = true;
                step_modified = true;
            }
        }

        if step_modified {
            state.revision += 1;
            self.stroke_revision = state.revision;
        }
        self.last_point = Some((x, y));
        step_modified
    }

    /// Shade brush: step one pixel darker (lighter with Shift) along the
    /// palette ramp, once per stroke. Transparent pixels are left alone.
    fn shade_at(&mut self, state: &mut StudioState, x: i32, y: i32) -> bool {
        let offsets = brush_offsets(state.brush_size, state.brush_circle);
        let mut changed = false;
        for (dx, dy) in offsets {
            for (px, py) in mirrored_points(state, x + dx, y + dy) {
                changed |= self.shade_one(state, px, py);
            }
        }
        changed
    }

    fn shade_one(&mut self, state: &mut StudioState, x: i32, y: i32) -> bool {
        if state.selection.as_ref().map_or(false, |s| !s.contains(x, y)) || !self.shaded.insert((x, y)) {
            return false;
        }
        let Some(prev) = state.doc.get_pixel(x, y) else { return false };
        if prev.a == 0 {
            return false;
        }
        let next = state.doc.constrain(draw::shade_step(prev, &state.doc.palette.colors, !self.shift));
        next != prev && state.doc.set_pixel(x, y, next)
    }

    /// Set one brush footprint (and its symmetry copies) unless outside the
    /// selection, blocked by alpha lock, or already that color. True when anything changed.
    fn put_pixel(&mut self, state: &mut StudioState, x: i32, y: i32, color: RgbaColor) -> bool {
        let offsets = brush_offsets(state.brush_size, state.brush_circle);
        let mut changed = false;
        for (dx, dy) in offsets {
            for (px, py) in mirrored_points(state, x + dx, y + dy) {
                if state.selection.as_ref().map_or(false, |s| !s.contains(px, py)) {
                    continue;
                }
                if let Some(prev) = state.doc.get_pixel(px, py) {
                    if state.alpha_lock && color.a > 0 && prev.a == 0 {
                        continue;
                    }
                    if prev != color && state.doc.set_pixel(px, py, color) {
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Shapes and move: rebuild the layer from its state at drag start, then
    /// draw the shape (or place the lifted pixels) for the current point.
    fn redraw_from_base(&mut self, state: &mut StudioState, tool: ToolKind, x: i32, y: i32) -> bool {
        let (Some(base), Some(start)) = (self.layer_base.as_ref(), self.start) else { return false };
        state.doc.active_layer_mut().pixels.clone_from(base);
        let c = state.primary_color;
        let (mut x1, mut y1) = (x, y);
        if self.shift && tool.is_shape() {
            (x1, y1) = constrain_point(tool, start, (x, y), state.iso);
        }
        let doc = &mut state.doc;
        match tool {
            ToolKind::Line => {
                draw::line(doc, start.0, start.1, x1, y1, c);
            }
            ToolKind::Rect | ToolKind::Ellipse => {
                let b = Selection::from_corners(start, (x1, y1));
                let (bw, bh) = (b.w as i32, b.h as i32);
                let filled = self.ctrl ^ state.shape_filled;
                if tool == ToolKind::Ellipse {
                    draw::ellipse(doc, b.x, b.y, bw, bh, filled, c);
                } else if filled {
                    doc.fill_rect(b.x, b.y, b.w, b.h, c);
                } else {
                    draw::rect_outline(doc, b.x, b.y, bw, bh, c);
                }
            }
            ToolKind::Move => {
                if let Some((from, clip)) = &self.lifted {
                    let (dx, dy) = (x - start.0, y - start.1);
                    selection::clear_region(doc, from);
                    selection::stamp(doc, clip, from.x + dx, from.y + dy);
                    if self.had_selection {
                        state.selection = Some(from.offset(dx, dy));
                    }
                }
            }
            _ => {}
        }
        if tool.is_shape() {
            let base = self.layer_base.take().unwrap_or_default();
            mirror_changes(state, &base);
            restore_outside_selection(state, &base);
            if state.alpha_lock {
                let layer = state.doc.active_layer_mut();
                for (px, &orig) in layer.pixels.iter_mut().zip(base.iter()) {
                    if orig.a == 0 {
                        *px = orig;
                    }
                }
            }
            self.layer_base = Some(base);
        }
        let changed = self.layer_base.as_ref().map_or(false, |b| *b != state.doc.active_layer_ref().pixels);
        self.stroke_modified = changed;
        state.revision += 1;
        self.stroke_revision = state.revision;
        true
    }

    /// Gradient: rebuild the layer from the drag start, then fill the masked
    /// region from the start point to `(x, y)` (Shift snaps to 45 degrees).
    /// Symmetry is not applied: the gradient already spans the whole region.
    fn redraw_gradient(&mut self, state: &mut StudioState, x: i32, y: i32) -> bool {
        let (Some(base), Some(start), Some(mask)) = (self.layer_base.as_ref(), self.start, self.gradient_mask.as_ref()) else {
            return false;
        };
        state.doc.active_layer_mut().pixels.clone_from(base);
        let end = if self.shift { constrain_point(ToolKind::Line, start, (x, y), state.iso) } else { (x, y) };
        let g = gradient::Gradient::new(
            state.primary_color,
            state.secondary_color,
            state.gradient_mode,
            state.gradient_shape,
            start,
            end,
            &state.doc.palette.colors,
        );
        gradient::fill(&mut state.doc, mask, &g, state.alpha_lock);
        self.stroke_modified = *base != state.doc.active_layer_ref().pixels;
        state.revision += 1;
        self.stroke_revision = state.revision;
        true
    }

    /// The gradient line being dragged (start, current point), for a guide overlay.
    pub fn gradient_line(&self) -> Option<((i32, i32), (i32, i32))> {
        self.gradient_mask.as_ref()?;
        Some((self.start?, self.last_point?))
    }

    pub fn end_stroke(&mut self, state: &mut StudioState) -> bool {
        if self.selecting {
            let clicked = self.start == self.last_point;
            if clicked {
                // A plain click without dragging clears the selection.
                state.selection = if self.sel_op == SelectOp::Replace { None } else { self.sel_base.take() };
            } else if !self.lasso.is_empty() {
                let picked = selection::lasso(&self.lasso, state.doc.width, state.doc.height);
                state.selection = Selection::combine(self.sel_base.as_ref(), picked, self.sel_op);
            }
            self.lasso.clear();
            self.sel_base = None;
            self.selecting = false;
            self.start = None;
            self.last_point = None;
            state.revision += 1;
            return false;
        }
        let snapshot = self.stroke_snapshot.take();
        let modified = self.stroke_modified;
        let expected_revision = self.stroke_revision;
        self.last_point = None;
        self.stroke_modified = false;
        self.stroke_revision = 0;
        self.start = None;
        self.layer_base = None;
        self.lifted = None;
        self.shaded.clear();
        self.gradient_mask = None;

        if let Some(snap) = snapshot {
            if state.revision == expected_revision && modified {
                state.history.push(snap);
                return true;
            }
        }
        false
    }

    // ---------- tilemap layers ----------

    fn tile_begin(&mut self, state: &mut StudioState, tool: ToolKind, x: i32, y: i32) -> bool {
        match tool {
            ToolKind::Eyedropper => {
                pick_tile(state, x, y);
                false
            }
            ToolKind::BucketFill => {
                let (x, y) = state.wrap_point(x, y);
                let Some((c, r, _)) = state.doc.tile_at(x, y) else { return false };
                let snapshot = state.doc.clone();
                let changed = match state.brush_terrain() {
                    Some(t) => {
                        let cells = state.doc.fill_region(c, r);
                        cells.into_iter().fold(0, |n, (x, y)| n + state.doc.paint_terrain(x, y, Some(t)) as u32)
                    }
                    None => {
                        let id = state.tile_brush();
                        state.doc.fill_tiles(c, r, id)
                    }
                };
                if changed > 0 {
                    state.history.push(snapshot);
                    state.revision += 1;
                    return true;
                }
                false
            }
            ToolKind::Pencil | ToolKind::Eraser | ToolKind::Line | ToolKind::Rect => {
                self.stroke_snapshot = Some(state.doc.clone());
                self.stroke_revision = state.revision;
                self.stroke_modified = false;
                self.start = Some((x, y));
                self.last_point = Some((x, y));
                self.tile_paint(state, tool, x, y)
            }
            _ => false,
        }
    }

    fn tile_continue(&mut self, state: &mut StudioState, tool: ToolKind, x: i32, y: i32) -> bool {
        if self.stroke_snapshot.is_none() {
            return false;
        }
        if state.revision != self.stroke_revision {
            self.abort_stroke();
            return false;
        }
        if Some((x, y)) == self.last_point {
            return false;
        }
        let changed = self.tile_paint(state, tool, x, y);
        self.last_point = Some((x, y));
        changed
    }

    /// Pencil/Eraser stamp tiles along the drag; Line and Rect redraw from
    /// the layer as it was when the drag started.
    fn tile_paint(&mut self, state: &mut StudioState, tool: ToolKind, x: i32, y: i32) -> bool {
        let (tw, th) = match state.doc.tileset.as_ref() {
            Some(ts) => (ts.tile_w as i32, ts.tile_h as i32),
            None => return false,
        };
        let cell = |(px, py): (i32, i32)| (px.div_euclid(tw), py.div_euclid(th));
        let id = if tool == ToolKind::Eraser { 0 } else { state.tile_brush() };
        let terrain = state.brush_terrain();
        // Eraser always goes through paint_terrain so terrain edges heal around the hole.
        let put = |doc: &mut CanvasDocument, c: i32, r: i32| -> bool {
            match (tool, terrain) {
                (ToolKind::Eraser, _) => doc.paint_terrain(c, r, None),
                (_, Some(t)) => doc.paint_terrain(c, r, Some(t)),
                _ => doc.set_tile(c, r, id),
            }
        };
        let mut changed = false;
        if matches!(tool, ToolKind::Line | ToolKind::Rect) {
            let (Some(snap), Some(start)) = (self.stroke_snapshot.as_ref(), self.start) else { return false };
            let (f, l) = (state.doc.active_frame, state.doc.active_layer);
            state.doc.frames[f].layers[l] = snap.frames[f].layers[l].clone();
            let (a, b) = (cell(start), cell((x, y)));
            if tool == ToolKind::Rect {
                for r in a.1.min(b.1)..=a.1.max(b.1) {
                    for c in a.0.min(b.0)..=a.0.max(b.0) {
                        put(&mut state.doc, c, r);
                    }
                }
            } else {
                for (c, r) in bresenham_line(a.0, a.1, b.0, b.1) {
                    put(&mut state.doc, c, r);
                }
            }
            self.stroke_modified = state.doc.frames[f].layers[l] != snap.frames[f].layers[l];
            changed = true;
        } else {
            let (a, b) = (cell(self.last_point.unwrap_or((x, y))), cell((x, y)));
            for (c, r) in bresenham_line(a.0, a.1, b.0, b.1) {
                changed |= put(&mut state.doc, c, r);
            }
            self.stroke_modified |= changed;
        }
        if changed {
            state.revision += 1;
            self.stroke_revision = state.revision;
        }
        changed
    }

    /// Move the selection's pixels (or the whole layer) by one step as a single
    /// undoable edit, e.g. for arrow-key nudges.
    pub fn nudge(&mut self, state: &mut StudioState, dx: i32, dy: i32) -> bool {
        if self.is_stroke_active() {
            return false;
        }
        if !self.begin_stroke(state, ToolKind::Move, 0, 0) && self.stroke_snapshot.is_none() {
            return false;
        }
        self.continue_stroke(state, ToolKind::Move, dx, dy);
        self.end_stroke(state)
    }
}

/// Shift-drag: lines snap to 0/45/90 degrees (or 0/90 and 2:1 iso angles in
/// isometric mode); boxes become squares.
fn constrain_point(tool: ToolKind, start: (i32, i32), p: (i32, i32), iso: bool) -> (i32, i32) {
    let (dx, dy) = (p.0 - start.0, p.1 - start.1);
    if tool == ToolKind::Line && iso {
        // Project onto each allowed direction, snap to a whole number of
        // steps so 2:1 lines end exactly on the pattern, keep the nearest.
        let mut best = (0, 0);
        let mut best_d = i64::MAX;
        for (ux, uy) in [(1, 0), (0, 1), (2, 1), (2, -1)] {
            let len2 = (ux * ux + uy * uy) as f32;
            let t = ((dx * ux + dy * uy) as f32 / len2).round() as i32;
            let (cx, cy) = (t * ux, t * uy);
            let d = ((cx - dx) as i64).pow(2) + ((cy - dy) as i64).pow(2);
            if d < best_d {
                best_d = d;
                best = (cx, cy);
            }
        }
        return (start.0 + best.0, start.1 + best.1);
    }
    if tool == ToolKind::Line {
        let (ax, ay) = (dx.abs(), dy.abs());
        if ax > ay * 2 {
            return (p.0, start.1);
        }
        if ay > ax * 2 {
            return (start.0, p.1);
        }
    }
    let m = dx.abs().max(dy.abs());
    (start.0 + m * dx.signum(), start.1 + m * dy.signum())
}

/// Undo changes outside the selection, so tools only paint inside it.
fn restore_outside_selection(state: &mut StudioState, base: &[RgbaColor]) {
    let Some(sel) = state.selection.clone() else { return };
    let w = state.doc.width as i32;
    let layer = &mut state.doc.active_layer_mut().pixels;
    if layer.len() != base.len() {
        return;
    }
    for (i, (px, b)) in layer.iter_mut().zip(base).enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        if !sel.contains(x, y) {
            *px = *b;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bresenham_and_stroke_abort_on_external_revision() {
        let line = bresenham_line(0, 0, 3, 2);
        assert_eq!(line.first(), Some(&(0, 0)));
        assert_eq!(line.last(), Some(&(3, 2)));
        assert_eq!(line.len(), 4);

        let mut state = StudioState::new();
        state.primary_color = RgbaColor::rgb(255, 0, 0);
        let mut tc = ToolController::new();
        assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 0, 0));
        assert!(tc.continue_stroke(&mut state, ToolKind::Pencil, 3, 0));
        assert!(tc.end_stroke(&mut state));
        assert!(state.history.can_undo());

        // External revision bump aborts active stroke cleanly.
        assert!(tc.begin_stroke(&mut state, ToolKind::Pencil, 5, 5));
        state.apply_fill_rect(10, 10, 2, 2, RgbaColor::WHITE);
        assert!(!tc.continue_stroke(&mut state, ToolKind::Pencil, 7, 5));
        assert!(!tc.is_stroke_active());
    }

    #[test]
    fn eyedropper_ignores_transparent_and_pushes_no_undo() {
        let mut state = StudioState::new();
        let initial = RgbaColor::rgb(12, 34, 56);
        state.primary_color = initial;
        let mut tc = ToolController::new();
        tc.begin_stroke(&mut state, ToolKind::Eyedropper, 0, 0);
        assert_eq!(state.primary_color, initial);
        assert!(!state.history.can_undo());

        let green = RgbaColor::rgb(0, 200, 100);
        state.doc.set_pixel(1, 1, green);
        tc.begin_stroke(&mut state, ToolKind::Eyedropper, 1, 1);
        assert_eq!(state.primary_color, green);
        assert!(!state.history.can_undo());
    }

    fn drag(tc: &mut ToolController, s: &mut StudioState, tool: ToolKind, from: (i32, i32), to: (i32, i32)) {
        tc.begin_stroke(s, tool, from.0, from.1);
        tc.continue_stroke(s, tool, to.0, to.1);
        tc.end_stroke(s);
    }

    fn opaque(s: &StudioState) -> usize {
        s.doc.active_layer_ref().pixels.iter().filter(|p| p.a > 0).count()
    }

    #[test]
    fn shape_tools_preview_live_and_commit_one_undo_step() {
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(16, 16, RgbaColor::TRANSPARENT).unwrap();
        s.primary_color = RgbaColor::rgb(255, 0, 0);
        let mut tc = ToolController::new();

        // Dragging back and forth leaves only the final shape.
        tc.begin_stroke(&mut s, ToolKind::Rect, 2, 2);
        tc.continue_stroke(&mut s, ToolKind::Rect, 12, 12);
        tc.continue_stroke(&mut s, ToolKind::Rect, 5, 5);
        assert!(tc.end_stroke(&mut s));
        assert_eq!(opaque(&s), 12, "4x4 outline");
        assert!(s.undo());
        assert_eq!(opaque(&s), 0);

        tc.ctrl = true;
        drag(&mut tc, &mut s, ToolKind::Rect, (0, 0), (3, 2));
        assert_eq!(opaque(&s), 12, "filled 4x3");
        tc.ctrl = false;

        // Shift snaps a shallow line to horizontal.
        s.doc = CanvasDocument::new_canvas(16, 16, RgbaColor::TRANSPARENT).unwrap();
        tc.shift = true;
        drag(&mut tc, &mut s, ToolKind::Line, (1, 5), (10, 6));
        assert_eq!(s.doc.get_pixel(10, 5), Some(s.primary_color));
        assert_eq!(opaque(&s), 10);
        // Shift makes the ellipse box square.
        s.doc = CanvasDocument::new_canvas(16, 16, RgbaColor::TRANSPARENT).unwrap();
        drag(&mut tc, &mut s, ToolKind::Ellipse, (0, 0), (9, 3));
        let ys: Vec<i32> = (0..16).filter(|&y| (0..16).any(|x| s.doc.get_pixel(x, y).unwrap().a > 0)).collect();
        assert_eq!((ys.first(), ys.last()), (Some(&0), Some(&9)));
    }

    #[test]
    fn iso_mode_snaps_lines_to_two_to_one() {
        // Near 2:1 drags land exactly on the iso diagonal, both ways.
        assert_eq!(constrain_point(ToolKind::Line, (0, 0), (9, 4), true), (8, 4));
        assert_eq!(constrain_point(ToolKind::Line, (0, 0), (-10, 6), true), (-10, 5));
        // Flat and steep drags still go horizontal / vertical.
        assert_eq!(constrain_point(ToolKind::Line, (0, 0), (10, 1), true), (10, 0));
        assert_eq!(constrain_point(ToolKind::Line, (0, 0), (1, 10), true), (0, 10));
        // Off: the usual 45-degree snap.
        assert_eq!(constrain_point(ToolKind::Line, (0, 0), (9, 8), false), (9, 9));
    }

    #[test]
    fn select_move_and_clip_to_selection() {
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        s.doc.set_pixel(1, 1, red);
        s.doc.set_pixel(6, 6, red);
        let mut tc = ToolController::new();

        drag(&mut tc, &mut s, ToolKind::Select, (0, 0), (2, 2));
        assert_eq!(s.selection, Some(Selection::rect(0, 0, 3, 3)));

        // Move drags only the selected pixel, and the selection follows.
        drag(&mut tc, &mut s, ToolKind::Move, (1, 1), (4, 2));
        assert_eq!(s.doc.get_pixel(1, 1), Some(RgbaColor::TRANSPARENT));
        assert_eq!(s.doc.get_pixel(4, 2), Some(red));
        assert_eq!(s.doc.get_pixel(6, 6), Some(red));
        assert_eq!(s.selection, Some(Selection::rect(3, 1, 3, 3)));
        assert!(s.undo());
        assert_eq!(s.doc.get_pixel(1, 1), Some(red));

        // Painting is clipped to the selection.
        s.selection = Some(Selection::rect(0, 0, 2, 8));
        s.primary_color = RgbaColor::rgb(0, 0, 255);
        drag(&mut tc, &mut s, ToolKind::Pencil, (0, 4), (7, 4));
        assert_eq!(s.doc.get_pixel(1, 4), Some(s.primary_color));
        assert_eq!(s.doc.get_pixel(2, 4), Some(RgbaColor::TRANSPARENT));
        tc.begin_stroke(&mut s, ToolKind::BucketFill, 0, 7);
        assert_eq!(s.doc.get_pixel(1, 7).unwrap().a, 255);
        assert_eq!(s.doc.get_pixel(5, 7), Some(RgbaColor::TRANSPARENT));

        // A click with Select clears it; arrow nudge moves the whole layer.
        drag(&mut tc, &mut s, ToolKind::Select, (3, 3), (3, 3));
        assert_eq!(s.selection, None);
        assert!(tc.nudge(&mut s, 1, 0));
        assert_eq!(s.doc.get_pixel(7, 6), Some(red));
    }

    #[test]
    fn locked_layers_ignore_drawing_and_clipboard_round_trips() {
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        let mut tc = ToolController::new();
        s.apply_manage_layer("lock", "Layer 1").unwrap();
        s.primary_color = RgbaColor::rgb(9, 9, 9);
        assert!(!tc.begin_stroke(&mut s, ToolKind::Pencil, 1, 1));
        drag(&mut tc, &mut s, ToolKind::Rect, (0, 0), (4, 4));
        assert_eq!(opaque(&s), 0);
        s.apply_manage_layer("unlock", "Layer 1").unwrap();

        s.doc.set_pixel(0, 0, RgbaColor::WHITE);
        s.selection = Some(Selection::rect(0, 0, 2, 2));
        assert!(s.cut_selection());
        assert_eq!(opaque(&s), 0);
        s.selection = Some(Selection::rect(5, 5, 1, 1));
        assert!(s.paste());
        assert_eq!(s.doc.get_pixel(5, 5), Some(RgbaColor::WHITE));
        assert_eq!(s.selection, Some(Selection::rect(5, 5, 2, 2)));
    }

    #[test]
    fn wand_lasso_modifiers_and_masked_move() {
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        s.doc.fill_rect(0, 0, 2, 2, red);
        s.doc.set_pixel(5, 5, red);
        let mut tc = ToolController::new();

        // Wand picks the connected block; Shift adds the far pixel (by color).
        tc.begin_stroke(&mut s, ToolKind::MagicWand, 0, 0);
        assert_eq!(s.selection, Some(Selection::rect(0, 0, 2, 2)));
        s.wand_contiguous = false;
        tc.shift = true;
        tc.begin_stroke(&mut s, ToolKind::MagicWand, 5, 5);
        assert_eq!(s.selection.as_ref().map(|s| s.count()), Some(5));
        tc.shift = false;

        // Ctrl-drag with the rectangle subtracts.
        tc.ctrl = true;
        drag(&mut tc, &mut s, ToolKind::Select, (4, 4), (7, 7));
        tc.ctrl = false;
        assert_eq!(s.selection, Some(Selection::rect(0, 0, 2, 2)));

        // Lasso replaces with the drawn loop; a plain click clears.
        tc.begin_stroke(&mut s, ToolKind::Lasso, 4, 4);
        for p in [(6, 4), (6, 6), (4, 6)] {
            tc.continue_stroke(&mut s, ToolKind::Lasso, p.0, p.1);
        }
        assert_eq!(tc.lasso_path().len(), 4);
        tc.end_stroke(&mut s);
        assert_eq!(s.selection, Some(Selection::rect(4, 4, 3, 3)));
        drag(&mut tc, &mut s, ToolKind::Lasso, (1, 1), (1, 1));
        assert_eq!(s.selection, None);

        // Moving a shaped selection carries only the selected pixels.
        s.doc.set_pixel(1, 0, RgbaColor::WHITE);
        s.wand_contiguous = true;
        tc.begin_stroke(&mut s, ToolKind::MagicWand, 0, 0);
        assert_eq!(s.selection.as_ref().map(|s| s.count()), Some(3));
        drag(&mut tc, &mut s, ToolKind::Move, (0, 0), (0, 3));
        assert_eq!(s.doc.get_pixel(1, 0), Some(RgbaColor::WHITE), "unselected pixel stays");
        assert_eq!(s.doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));
        assert_eq!(s.doc.get_pixel(0, 3), Some(red));
        assert_eq!(s.doc.get_pixel(1, 3), Some(RgbaColor::TRANSPARENT), "the hole moved too");
        assert!(s.selection.as_ref().is_some_and(|sel| sel.contains(0, 3) && !sel.contains(1, 3)));

        // Painting is clipped to the shaped selection.
        s.primary_color = RgbaColor::rgb(0, 0, 255);
        drag(&mut tc, &mut s, ToolKind::Pencil, (0, 4), (3, 4));
        assert_eq!(s.doc.get_pixel(1, 4), Some(s.primary_color));
        assert_eq!(s.doc.get_pixel(2, 4), Some(RgbaColor::TRANSPARENT));

        // Flipping a shaped selection flips its mask too.
        let before = s.selection.clone().unwrap();
        s.transform_selection(crate::canvas::Transform::FlipH).unwrap();
        let after = s.selection.clone().unwrap();
        assert_eq!(after.count(), before.count());
        assert!(after.contains(1, 3) && !after.contains(0, 3));
    }

    #[test]
    fn layer_opacity_scales_compositing() {
        let mut doc = CanvasDocument::new_canvas(1, 1, RgbaColor::rgb(200, 0, 0)).unwrap();
        doc.set_layer_opacity(0, 51).unwrap();
        assert_eq!(doc.composite_frame(0).unwrap()[0].a, 51);
        let json = serde_json::to_string(&doc).unwrap().replace(",\"opacity\":51,\"locked\":false", "");
        let old: CanvasDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(old.frames[0].layers[0].opacity, 255, "old projects load fully opaque");
    }

    #[test]
    fn pixel_perfect_alpha_lock_circle_brush_and_global_fill() {
        // Circle 3x3 has 5 pixels (plus shape), square 3x3 has 9
        assert_eq!(brush_offsets(3, true).len(), 5);
        assert_eq!(brush_offsets(3, false).len(), 9);

        // Pixel-perfect cleans an L-corner (1,1)->(2,1)->(2,2) into (1,1)->(2,2)
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(6, 6, RgbaColor::TRANSPARENT).unwrap();
        s.primary_color = RgbaColor::WHITE;
        s.pixel_perfect = true;
        let mut tc = ToolController::new();
        assert!(tc.begin_stroke(&mut s, ToolKind::Pencil, 1, 1));
        tc.continue_stroke(&mut s, ToolKind::Pencil, 2, 1);
        tc.continue_stroke(&mut s, ToolKind::Pencil, 2, 2);
        tc.end_stroke(&mut s);
        assert_eq!(s.doc.get_pixel(1, 1), Some(RgbaColor::WHITE));
        assert_eq!(s.doc.get_pixel(2, 1), Some(RgbaColor::TRANSPARENT));
        assert_eq!(s.doc.get_pixel(2, 2), Some(RgbaColor::WHITE));

        // Alpha lock blocks painting over transparent pixels, allows opaque
        s.alpha_lock = true;
        assert!(!tc.begin_stroke(&mut s, ToolKind::Pencil, 0, 0));
        assert_eq!(s.doc.get_pixel(0, 0), Some(RgbaColor::TRANSPARENT));
        s.primary_color = RgbaColor::rgb(255, 0, 0);
        assert!(tc.begin_stroke(&mut s, ToolKind::Pencil, 1, 1));
        tc.end_stroke(&mut s);
        assert_eq!(s.doc.get_pixel(1, 1), Some(RgbaColor::rgb(255, 0, 0)));

        // Global bucket fill replaces disconnected matching pixels
        s.alpha_lock = false;
        s.bucket_contiguous = false;
        s.doc.set_pixel(4, 4, RgbaColor::rgb(255, 0, 0));
        s.primary_color = RgbaColor::rgb(0, 255, 0);
        assert!(tc.begin_stroke(&mut s, ToolKind::BucketFill, 1, 1));
        assert_eq!(s.doc.get_pixel(1, 1), Some(RgbaColor::rgb(0, 255, 0)));
        assert_eq!(s.doc.get_pixel(4, 4), Some(RgbaColor::rgb(0, 255, 0)));
    }

    #[test]
    fn gradient_tool_previews_fills_region_and_undoes_in_one_step() {
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(8, 4, RgbaColor::TRANSPARENT).unwrap();
        let (a, b) = (RgbaColor::rgb(255, 0, 0), RgbaColor::rgb(0, 0, 255));
        (s.primary_color, s.secondary_color) = (a, b);
        // A wall at x = 5 stops the contiguous region.
        for y in 0..4 {
            s.doc.set_pixel(5, y, RgbaColor::BLACK);
        }
        let mut tc = ToolController::new();
        assert!(tc.begin_stroke(&mut s, ToolKind::Gradient, 0, 0));
        tc.continue_stroke(&mut s, ToolKind::Gradient, 2, 0);
        assert_eq!(tc.gradient_line(), Some(((0, 0), (2, 0))));
        tc.continue_stroke(&mut s, ToolKind::Gradient, 4, 0);
        assert!(tc.end_stroke(&mut s));
        assert_eq!(s.doc.get_pixel(0, 2), Some(a));
        assert_eq!(s.doc.get_pixel(4, 2), Some(b));
        assert_eq!(s.doc.get_pixel(6, 2), Some(RgbaColor::TRANSPARENT), "outside the region");
        assert!(s.doc.active_layer_ref().pixels.iter().all(|p| [a, b, RgbaColor::BLACK, RgbaColor::TRANSPARENT].contains(p)));
        assert!(s.undo());
        assert_eq!(s.doc.get_pixel(0, 2), Some(RgbaColor::TRANSPARENT));
        assert!(!s.history.can_undo(), "the whole drag was one step");

        // With a selection, only the selection is painted.
        s.selection = Some(Selection::rect(6, 0, 2, 2));
        drag(&mut tc, &mut s, ToolKind::Gradient, (6, 0), (7, 0));
        assert_eq!(s.doc.get_pixel(7, 1), Some(b));
        assert_eq!(s.doc.get_pixel(7, 2), Some(RgbaColor::TRANSPARENT));
    }
}
