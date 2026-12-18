pub mod document;
pub mod draw;
pub mod gradient;
pub mod history;
pub mod icon;
pub mod layer;
pub mod lint;
pub mod palette;
pub mod reference;
pub mod selection;
pub mod sprite_ops;
pub mod tags;
pub mod tilemap;
pub mod tools;
pub mod transform;
pub mod blend;
pub mod stack;
pub mod tiled;

pub use reference::ReferenceImage;
pub use selection::{Clip, SelectOp, Selection};
pub use tags::{AnimationTag, TagDirection};

use std::sync::{Arc, Mutex};

pub use document::{
    grayscale_palette, CanvasDocument, ColorMode, DEFAULT_CANVAS_HEIGHT, DEFAULT_CANVAS_WIDTH, DEFAULT_FPS, MAX_CANVAS_SIZE,
    MIN_CANVAS_SIZE,
};
pub use history::{History, MAX_HISTORY};
pub use layer::{blend_over, Frame, Layer, TextFont, TextObject};
pub use palette::{parse_hex_color, Palette, PaletteFormat, RgbaColor};
pub use tools::{bresenham_line, brush_bounds, brush_offsets, sample_eyedropper, ToolController, ToolKind};
pub use transform::Transform;
pub use blend::BlendMode;
pub use stack::{StackImage, StackOptions};
pub use tiled::TiledMode;

pub type SharedStudioState = Arc<Mutex<StudioState>>;
pub type RepaintCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug)]
pub struct StudioState {
    pub doc: CanvasDocument,
    pub history: History,
    pub primary_color: RgbaColor,
    pub secondary_color: RgbaColor,
    pub brush_size: u32,
    pub brush_circle: bool,
    pub pixel_perfect: bool,
    pub alpha_lock: bool,
    pub bucket_contiguous: bool,
    pub shape_filled: bool,
    pub revision: u64,
    pub last_mcp_tool: Option<String>,
    /// Locked reference image drawn under the canvas; not saved or exported.
    pub reference: Option<ReferenceImage>,
    /// Selected pixels on the canvas (not part of undo history).
    pub selection: Option<Selection>,
    /// Pixels from the last copy or cut.
    pub clipboard: Option<Clip>,
    /// Tile the tilemap brush paints with (1-based; 0 erases).
    pub active_tile: u32,
    /// Flip/rotate flags stamped with the brush tile (tilemap::FLIP_*).
    pub tile_flags: u32,
    /// When set, the tile brush paints this terrain and auto-picks edges.
    pub active_terrain: Option<usize>,
    /// Symmetry brush: strokes are mirrored across the canvas center (not saved).
    pub mirror_x: bool,
    pub mirror_y: bool,
    /// Isometric mode: 2:1 diamond grid overlay, and Shift snaps lines to
    /// 2:1 iso angles instead of 45 degrees (not saved).
    pub iso: bool,
    /// Width of one iso tile in pixels; its height is half of this.
    pub iso_tile_w: u32,
    /// Magic wand: only connected pixels (off = every pixel of that color).
    pub wand_contiguous: bool,
    /// Gradient tool: how the two colors mix (dither by default) and its shape.
    pub gradient_mode: gradient::GradientMode,
    pub gradient_shape: gradient::GradientShape,
    /// Tiled mode: the canvas is shown repeated and strokes wrap around the edges (not saved).
    pub tiled: TiledMode,
    /// Dim the repeated copies in tiled mode so the real canvas stands out.
    pub tiled_dim: bool,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            doc: CanvasDocument::default(),
            history: History::new(),
            primary_color: RgbaColor::BLACK,
            secondary_color: RgbaColor::WHITE,
            brush_size: 1,
            brush_circle: false,
            pixel_perfect: false,
            alpha_lock: false,
            bucket_contiguous: true,
            shape_filled: false,
            revision: 0,
            last_mcp_tool: None,
            reference: None,
            selection: None,
            clipboard: None,
            active_tile: 1,
            tile_flags: 0,
            active_terrain: None,
            mirror_x: false,
            mirror_y: false,
            iso: false,
            iso_tile_w: 16,
            wand_contiguous: true,
            gradient_mode: gradient::GradientMode::Dither,
            gradient_shape: gradient::GradientShape::Linear,
            tiled: TiledMode::Off,
            tiled_dim: true,
        }
    }
}

impl StudioState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn swap_colors(&mut self) {
        std::mem::swap(&mut self.primary_color, &mut self.secondary_color);
    }

    pub fn set_brush_size(&mut self, size: u32) {
        self.brush_size = size.clamp(1, 8);
    }

    /// The value a tile brush stamps: tile id plus flip/rotate flags.
    pub fn tile_brush(&self) -> u32 {
        if self.active_tile == 0 { 0 } else { self.active_tile | self.tile_flags }
    }

    /// The brush terrain, if it still exists.
    pub fn brush_terrain(&self) -> Option<usize> {
        let n = self.doc.tileset.as_ref().map_or(0, |t| t.terrains.len());
        self.active_terrain.filter(|t| *t < n)
    }

    pub fn new_shared() -> SharedStudioState {
        Arc::new(Mutex::new(Self::new()))
    }

    pub fn apply_create_canvas(
        &mut self,
        width: u32,
        height: u32,
        bg_color: RgbaColor,
        preserve_existing: bool,
    ) -> Result<(), String> {
        self.selection = None;
        CanvasDocument::validate_dimensions(width, height)?;
        let snapshot = self.doc.clone();
        if preserve_existing {
            self.doc.resize(width, height, bg_color)?;
        } else {
            self.doc = CanvasDocument::new_canvas(width, height, bg_color)?;
        }
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    /// Fresh sprite with a color mode (one undo step). Grayscale sprites get a gray
    /// palette; the background is mapped into the mode too.
    pub fn apply_new_sprite(
        &mut self,
        width: u32,
        height: u32,
        bg_color: RgbaColor,
        mode: ColorMode,
    ) -> Result<(), String> {
        self.selection = None;
        let mut doc = CanvasDocument::new_canvas(width, height, RgbaColor::TRANSPARENT)?;
        if mode == ColorMode::Grayscale {
            doc.palette.colors = grayscale_palette();
        }
        doc.color_mode = mode;
        let bg = doc.constrain(bg_color);
        for p in doc.frames[0].layers[0].pixels.iter_mut() {
            *p = bg;
        }
        let snapshot = std::mem::replace(&mut self.doc, doc);
        self.history.push(snapshot);
        self.primary_color = self.doc.constrain(self.primary_color);
        if self.primary_color.a == 0 {
            self.primary_color = RgbaColor::BLACK;
        }
        self.revision += 1;
        Ok(())
    }

    pub fn apply_set_pixels(&mut self, pixels: &[(i32, i32, RgbaColor)]) -> (u32, u32) {
        let mut in_bounds_count = 0u32;
        let mut out_of_bounds_count = 0u32;
        for &(x, y, _) in pixels {
            if self.doc.in_bounds(x, y) {
                in_bounds_count += 1;
            } else {
                out_of_bounds_count += 1;
            }
        }

        if in_bounds_count > 0 {
            let snapshot = self.doc.clone();
            for &(x, y, color) in pixels {
                self.doc.set_pixel(x, y, color);
            }
            self.history.push(snapshot);
            self.revision += 1;
        }

        (in_bounds_count, out_of_bounds_count)
    }

    pub fn apply_fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: RgbaColor) -> u32 {
        let snapshot = self.doc.clone();
        let written = self.doc.fill_rect(x, y, w, h, color);
        if written > 0 {
            self.history.push(snapshot);
            self.revision += 1;
        }
        written
    }

    pub fn apply_flood_fill(
        &mut self,
        x: i32,
        y: i32,
        color: RgbaColor,
    ) -> Result<u32, String> {
        let snapshot = self.doc.clone();
        let count = self.doc.flood_fill(x, y, color)?;
        if count > 0 {
            self.history.push(snapshot);
            self.revision += 1;
        }
        Ok(count)
    }

    pub fn apply_set_palette(&mut self, colors: Vec<RgbaColor>) -> Result<(), String> {
        if colors.is_empty() {
            return Err("Palette cannot be empty".to_string());
        }
        let snapshot = self.doc.clone();
        self.doc.palette.set_palette(colors)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    pub fn apply_add_palette_color(&mut self, color: RgbaColor) {
        if !self.doc.palette.colors.contains(&color) {
            let snapshot = self.doc.clone();
            self.doc.palette.add_color(color);
            self.history.push(snapshot);
            self.revision += 1;
        }
    }

    pub fn apply_remove_palette_color(&mut self, idx: usize) -> Result<(), String> {
        let snapshot = self.doc.clone();
        self.doc.palette.remove_color(idx)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    pub fn apply_manage_layer(&mut self, action: &str, name: &str) -> Result<String, String> {
        let snapshot = self.doc.clone();
        let message = self.doc.manage_layer(action, name)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(message)
    }

    pub fn apply_move_layer(&mut self, delta: isize) -> Result<(), String> {
        let snapshot = self.doc.clone();
        self.doc.move_layer(delta)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    pub fn apply_duplicate_layer(&mut self) -> Result<String, String> {
        let snapshot = self.doc.clone();
        let msg = self.doc.duplicate_layer()?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(msg)
    }

    pub fn apply_rasterize_text_layer(&mut self) -> Result<(), String> {
        let snapshot = self.doc.clone();
        self.doc.rasterize_active_text_layer()?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    pub fn apply_merge_layer_down(&mut self) -> Result<String, String> {
        let snapshot = self.doc.clone();
        let msg = self.doc.merge_layer_down()?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(msg)
    }

    pub fn apply_add_frame(&mut self) {
        let snapshot = self.doc.clone();
        self.doc.add_frame();
        self.history.push(snapshot);
        self.revision += 1;
    }

    pub fn apply_duplicate_frame(&mut self) {
        let snapshot = self.doc.clone();
        self.doc.duplicate_frame();
        self.history.push(snapshot);
        self.revision += 1;
    }

    pub fn apply_delete_frame(&mut self) -> Result<(), String> {
        if self.doc.frames.len() <= 1 {
            return Err("Cannot delete the last remaining frame".to_string());
        }
        let snapshot = self.doc.clone();
        self.doc.delete_frame()?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    pub fn apply_select_frame(&mut self, idx: usize) -> Result<(), String> {
        self.doc.select_frame(idx)?;
        self.revision += 1;
        Ok(())
    }

    pub fn apply_move_frame(&mut self, delta: isize) -> Result<(), String> {
        let snapshot = self.doc.clone();
        self.doc.move_frame(delta)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    pub fn apply_set_fps(&mut self, fps: u32) {
        self.doc.set_fps(fps);
        self.revision += 1;
    }

    /// Run a non-pixel document change (tags, frame timing) as one undo step.
    pub fn apply_doc_change<F>(&mut self, f: F) -> Result<(), String>
    where
        F: FnOnce(&mut CanvasDocument) -> Result<(), String>,
    {
        let snapshot = self.doc.clone();
        match f(&mut self.doc) {
            Ok(()) => {
                self.history.push(snapshot);
                self.revision += 1;
                Ok(())
            }
            Err(e) => {
                self.doc = snapshot;
                Err(e)
            }
        }
    }

    /// Run an edit as one undo step. `f` returns how many pixels changed;
    /// nothing is recorded when it returns 0 or an error.
    pub fn apply_edit<F>(&mut self, f: F) -> Result<u32, String>
    where
        F: FnOnce(&mut CanvasDocument) -> Result<u32, String>,
    {
        if self.doc.active_layer_ref().text.is_some() {
            return Err("Convert the active text layer to pixels before editing it".into());
        }
        let snapshot = self.doc.clone();
        match f(&mut self.doc) {
            Ok(0) => {
                self.doc = snapshot;
                Ok(0)
            }
            Ok(n) => {
                self.history.push(snapshot);
                self.revision += 1;
                Ok(n)
            }
            Err(e) => {
                self.doc = snapshot;
                Err(e)
            }
        }
    }

    /// Copy the selection (or the whole layer) to the clipboard.
    pub fn copy_selection(&mut self) -> bool {
        let sel = self.selection.clone().unwrap_or_else(|| Selection::all(&self.doc));
        match selection::copy_region(&self.doc, &sel) {
            Some(clip) => {
                self.clipboard = Some(clip);
                true
            }
            None => false,
        }
    }

    /// Clear the selected pixels on the active layer as one undo step.
    pub fn delete_selection(&mut self) -> u32 {
        let Some(sel) = self.selection.clone() else { return 0 };
        if self.doc.active_layer_ref().locked {
            return 0;
        }
        self.apply_edit(|d| Ok(selection::clear_region(d, &sel))).unwrap_or(0)
    }

    pub fn cut_selection(&mut self) -> bool {
        if self.selection.is_none() || !self.copy_selection() {
            return false;
        }
        self.delete_selection();
        true
    }

    /// Rotate, flip or scale the selection (or the whole active layer when
    /// nothing is selected) as one undo step. The result stays centered on
    /// where it was, and the selection grows or shrinks to match (a shaped
    /// selection turns with its pixels).
    pub fn transform_selection(&mut self, op: Transform) -> Result<u32, String> {
        if self.doc.active_layer_ref().locked {
            return Err("The active layer is locked".to_string());
        }
        if self.doc.is_tile_layer() {
            return Err("Transforms work on pixel layers, not tilemap layers".to_string());
        }
        let had_selection = self.selection.is_some();
        let sel = self.selection.clone().unwrap_or_else(|| Selection::all(&self.doc));
        let sel = sel.clamped(self.doc.width, self.doc.height).ok_or("The selection is outside the canvas")?;
        let clip = selection::copy_region(&self.doc, &sel).ok_or("Nothing to transform")?;
        let out = transform::apply(&clip, op)?;
        let (nx, ny) = (sel.x + (sel.w as i32 - out.w as i32) / 2, sel.y + (sel.h as i32 - out.h as i32) / 2);
        let new_sel = if sel.is_rect() {
            Some(Selection::rect(nx, ny, out.w, out.h))
        } else {
            let mask = transform::apply(&sel.mask_clip(), op)?;
            Selection::from_clip_alpha(&mask, nx, ny)
        };
        let n = self.apply_edit(|d| {
            let cleared = selection::clear_region(d, &sel);
            Ok(cleared + selection::stamp(d, &out, nx, ny))
        })?;
        if had_selection {
            self.selection = new_sel;
            self.revision += 1;
        }
        Ok(n)
    }

    /// Stamp the clipboard at the selection's corner (or the top-left) and
    /// select the pasted pixels so they can be moved.
    pub fn paste(&mut self) -> bool {
        let Some(clip) = self.clipboard.clone() else { return false };
        if self.doc.active_layer_ref().locked {
            return false;
        }
        let (x, y) = self
            .selection
            .as_ref()
            .and_then(|s| s.clamped(self.doc.width, self.doc.height))
            .map_or((0, 0), |s| (s.x, s.y));
        let _ = self.apply_edit(|d| Ok(selection::stamp(d, &clip, x, y)));
        self.selection = Some(Selection::rect(x, y, clip.w, clip.h));
        self.revision += 1;
        true
    }

    pub fn undo(&mut self) -> bool {
        let origin = self.doc.origin;
        if self.history.undo(&mut self.doc) {
            self.follow_origin(origin);
            self.revision += 1;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        let origin = self.doc.origin;
        if self.history.redo(&mut self.doc) {
            self.follow_origin(origin);
            self.revision += 1;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_state_atomic_validation_and_history_eviction() {
        let mut state = StudioState::new();
        assert!(state.apply_create_canvas(0, 10, RgbaColor::BLACK, false).is_err());
        assert!(state.apply_set_palette(vec![]).is_err());
        assert!(state.apply_manage_layer("delete", "Layer 1").is_err());
        assert!(state.apply_flood_fill(-1, 0, RgbaColor::WHITE).is_err());
        assert_eq!(state.revision, 0);
        assert!(!state.history.can_undo());

        for i in 0..(MAX_HISTORY + 10) {
            let color = RgbaColor::rgb((i % 250 + 1) as u8, 10, 20);
            state.apply_set_pixels(&[(0, 0, color)]);
        }
        assert_eq!(state.history.undo_len(), MAX_HISTORY);
        assert!(state.undo());
        assert!(state.redo());
    }
}
