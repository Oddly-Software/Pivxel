//! Whole-sprite operations: flatten, crop / autocrop and reversing frames.
//! Each `apply_*` on StudioState is one undo step.

use super::document::CanvasDocument;
use super::blend::blend_pixel;
use super::layer::{with_opacity, Layer};
use super::palette::RgbaColor;
use super::selection::Selection;
use super::tilemap::TileGrid;
use super::StudioState;

impl CanvasDocument {
    /// Merge every visible layer into a single "Flattened" layer in every frame,
    /// baking layer opacity in. Hidden layers are dropped; tilemap layers are
    /// baked into plain pixels.
    pub fn flatten(&mut self) -> Result<String, String> {
        let layers = &self.frames[0].layers;
        if !layers.iter().any(|l| l.visible) {
            return Err("No visible layers to flatten".to_string());
        }
        if layers.len() == 1 && layers[0].opacity == 255 && layers[0].tiles.is_none() {
            return Err("Nothing to flatten: the sprite has a single layer".to_string());
        }
        let count = layers.len();
        let baked_tiles = layers.iter().any(|l| l.visible && l.tiles.is_some());
        let len = (self.width as usize).saturating_mul(self.height as usize);
        let mut frames = std::mem::take(&mut self.frames);
        for frame in &mut frames {
            let mut out = vec![RgbaColor::TRANSPARENT; len];
            for layer in frame.layers.iter().filter(|l| l.visible) {
                for (dst, &src) in out.iter_mut().zip(layer.pixels.iter()) {
                    *dst = blend_pixel(*dst, with_opacity(src, layer.opacity), layer.blend);
                }
            }
            for p in out.iter_mut() {
                *p = self.constrain(*p);
            }
            let mut flat = Layer::new("Flattened", self.width, self.height, RgbaColor::TRANSPARENT);
            flat.pixels = out;
            frame.layers = vec![flat];
        }
        self.frames = frames;
        self.active_layer = 0;
        Ok(format!(
            "Flattened {} layers{}",
            count,
            if baked_tiles { " (tilemap layers became pixels)" } else { "" }
        ))
    }

    /// Tile size the canvas must stay aligned to, when the sprite has tilemap layers.
    pub fn tile_grid_step(&self) -> Option<(u32, u32)> {
        if !self.frames[0].layers.iter().any(|l| l.tiles.is_some()) {
            return None;
        }
        self.tileset.as_ref().map(|t| (t.tile_w, t.tile_h))
    }

    /// Cut the canvas down to a rectangle (clamped to the canvas) in every frame
    /// and layer. With tilemap layers the rectangle must start on the tile grid
    /// so cells stay whole. Returns the rectangle actually kept.
    pub fn crop(&mut self, x: i32, y: i32, w: u32, h: u32) -> Result<Selection, String> {
        let r = Selection::rect(x, y, w, h)
            .clamped(self.width, self.height)
            .ok_or("The crop area is outside the canvas")?;
        if r == Selection::all(self) {
            return Err("The crop area already covers the whole canvas".to_string());
        }
        let step = self.tile_grid_step();
        if let Some((tw, th)) = step {
            if r.x as u32 % tw != 0 || r.y as u32 % th != 0 {
                return Err(format!(
                    "This sprite has tilemap layers: the crop must start on the {}x{} tile grid",
                    tw, th
                ));
            }
        }
        Self::validate_dimensions(r.w, r.h)?;
        let (ow, cx, cy) = (self.width as usize, r.x as usize, r.y as usize);
        for frame in &mut self.frames {
            for layer in &mut frame.layers {
                let mut next = Vec::with_capacity(r.w as usize * r.h as usize);
                for row in cy..cy + r.h as usize {
                    let start = row * ow + cx;
                    next.extend_from_slice(&layer.pixels[start..start + r.w as usize]);
                }
                layer.pixels = next;
                if let Some(text) = layer.text.as_mut() {
                    text.x -= r.x;
                    text.y -= r.y;
                    layer.pixels = text.rasterize(r.w, r.h);
                }
                if let (Some(grid), Some((tw, th))) = (layer.tiles.as_mut(), step) {
                    let (dc, dr) = (r.x as u32 / tw, r.y as u32 / th);
                    let mut moved = TileGrid::new(grid.cols.saturating_sub(dc), grid.rows.saturating_sub(dr));
                    for row in 0..moved.rows {
                        for col in 0..moved.cols {
                            moved.cells[(row * moved.cols + col) as usize] =
                                grid.cells[((row + dr) * grid.cols + col + dc) as usize];
                        }
                    }
                    *grid = moved;
                }
            }
        }
        self.width = r.w;
        self.height = r.h;
        self.origin = (self.origin.0 + r.x, self.origin.1 + r.y);
        self.fit_tile_grids();
        Ok(r)
    }

    /// Smallest rectangle holding every non-transparent pixel of every frame and
    /// layer (hidden ones too), or None when the sprite is empty.
    pub fn content_bounds(&self) -> Option<Selection> {
        let w = self.width as usize;
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for layer in self.frames.iter().flat_map(|f| f.layers.iter()) {
            for (i, p) in layer.pixels.iter().enumerate() {
                if p.a == 0 {
                    continue;
                }
                let (x, y) = (i % w, i / w);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        if x0 == usize::MAX {
            return None;
        }
        Some(Selection::from_corners((x0 as i32, y0 as i32), (x1 as i32, y1 as i32)))
    }

    /// Trim transparent borders shared by all frames and layers. With tilemap
    /// layers the top-left is snapped back onto the tile grid.
    pub fn autocrop(&mut self) -> Result<Selection, String> {
        let mut b = self.content_bounds().ok_or("The sprite is empty: nothing to trim")?;
        if let Some((tw, th)) = self.tile_grid_step() {
            let (sx, sy) = (b.x - b.x % tw as i32, b.y - b.y % th as i32);
            b = Selection::rect(sx, sy, b.w + (b.x - sx) as u32, b.h + (b.y - sy) as u32);
        }
        if b == Selection::all(self) {
            return Err("No transparent border to trim".to_string());
        }
        self.crop(b.x, b.y, b.w, b.h)
    }

    /// Reverse the order of frames `from..=to` (inclusive, any order). Frame
    /// durations travel with their frames; tags lying inside the range are
    /// mirrored so they keep holding the same frames, other tags stay put.
    pub fn reverse_frames(&mut self, from: usize, to: usize) -> Result<(), String> {
        let (from, to) = (from.min(to), from.max(to));
        let n = self.frames.len();
        if to >= n {
            return Err(format!("Frame index {} out of range (0..{})", to, n));
        }
        if from == to {
            return Err("Pick at least two frames to reverse".to_string());
        }
        self.frames[from..=to].reverse();
        for t in &mut self.tags {
            if t.from >= from && t.to <= to {
                let (a, b) = (from + to - t.to, from + to - t.from);
                t.from = a;
                t.to = b;
            }
        }
        self.tags.sort_by_key(|t| (t.from, t.to));
        Ok(())
    }
}

impl StudioState {
    /// After the document's origin moved (crop, or undo/redo across one), move
    /// the reference image so it stays over the same pixels.
    pub(super) fn follow_origin(&mut self, before: (i32, i32)) {
        let after = self.doc.origin;
        if before == after {
            return;
        }
        if let Some(r) = self.reference.as_mut() {
            r.x += before.0 - after.0;
            r.y += before.1 - after.1;
        }
        self.selection = None;
    }

    fn apply_sprite_change<T, F>(&mut self, f: F) -> Result<T, String>
    where
        F: FnOnce(&mut CanvasDocument) -> Result<T, String>,
    {
        let snapshot = self.doc.clone();
        let before = self.doc.origin;
        match f(&mut self.doc) {
            Ok(v) => {
                self.history.push(snapshot);
                self.follow_origin(before);
                self.revision += 1;
                Ok(v)
            }
            Err(e) => {
                self.doc = snapshot;
                Err(e)
            }
        }
    }

    pub fn apply_flatten(&mut self) -> Result<String, String> {
        self.apply_sprite_change(|d| d.flatten())
    }

    pub fn apply_crop(&mut self, x: i32, y: i32, w: u32, h: u32) -> Result<Selection, String> {
        self.apply_sprite_change(|d| d.crop(x, y, w, h))
    }

    /// Crop to the marquee selection.
    pub fn apply_crop_to_selection(&mut self) -> Result<Selection, String> {
        let s = self.selection.clone().ok_or("Select an area to crop to first")?;
        self.apply_crop(s.x, s.y, s.w, s.h)
    }

    pub fn apply_autocrop(&mut self) -> Result<Selection, String> {
        self.apply_sprite_change(|d| d.autocrop())
    }

    pub fn apply_reverse_frames(&mut self, from: usize, to: usize) -> Result<(), String> {
        self.apply_sprite_change(|d| d.reverse_frames(from, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{ReferenceImage, TagDirection};

    const RED: RgbaColor = RgbaColor::new(255, 0, 0, 255);
    const BLUE: RgbaColor = RgbaColor::new(0, 0, 255, 255);

    #[test]
    fn merge_down_respects_opacity_and_visibility() {
        let mut d = CanvasDocument::new_canvas(2, 1, BLUE).unwrap();
        d.manage_layer("create", "Top").unwrap();
        d.set_pixel(0, 0, RED);
        d.set_pixel(1, 0, RED);
        d.set_layer_opacity(1, 128).unwrap();
        let expected = d.composite_frame(0).unwrap();
        d.merge_layer_down().unwrap();
        assert_eq!(d.frames[0].layers.len(), 1);
        assert_eq!(d.frames[0].layers[0].opacity, 255);
        assert_eq!(d.frames[0].layers[0].pixels, expected);

        // A hidden top layer adds nothing.
        let mut d = CanvasDocument::new_canvas(2, 1, BLUE).unwrap();
        d.manage_layer("create", "Top").unwrap();
        d.set_pixel(0, 0, RED);
        d.manage_layer("hide", "Top").unwrap();
        d.merge_layer_down().unwrap();
        assert_eq!(d.frames[0].layers[0].pixels, vec![BLUE, BLUE]);
        assert!(d.frames[0].layers[0].visible);

        // A half-transparent bottom layer gets its opacity baked in.
        let mut d = CanvasDocument::new_canvas(1, 1, BLUE).unwrap();
        d.set_layer_opacity(0, 51).unwrap();
        d.manage_layer("create", "Top").unwrap();
        d.merge_layer_down().unwrap();
        assert_eq!(d.frames[0].layers[0].pixels[0], RgbaColor::new(0, 0, 255, 51));

        // Both hidden: merged as shown, result stays hidden.
        let mut d = CanvasDocument::new_canvas(1, 1, BLUE).unwrap();
        d.manage_layer("hide", "Layer 1").unwrap();
        d.manage_layer("create", "Top").unwrap();
        d.set_pixel(0, 0, RED);
        d.manage_layer("hide", "Top").unwrap();
        d.merge_layer_down().unwrap();
        assert_eq!(d.frames[0].layers[0].pixels[0], RED);
        assert!(!d.frames[0].layers[0].visible);
    }

    #[test]
    fn flatten_matches_composite_on_every_frame() {
        let mut d = CanvasDocument::new_canvas(2, 2, BLUE).unwrap();
        d.manage_layer("create", "A").unwrap();
        d.set_pixel(0, 0, RED);
        d.set_layer_opacity(1, 100).unwrap();
        d.manage_layer("create", "Mul").unwrap();
        d.set_pixel(0, 0, RED);
        d.set_pixel(1, 0, RED);
        for fr in &mut d.frames {
            fr.layers[2].blend = super::super::blend::BlendMode::Multiply;
        }
        d.manage_layer("create", "Hidden").unwrap();
        d.set_pixel(1, 1, RED);
        d.manage_layer("hide", "Hidden").unwrap();
        d.duplicate_frame();
        let want: Vec<_> = (0..2).map(|f| d.composite_frame(f).unwrap()).collect();
        d.flatten().unwrap();
        for (f, w) in want.iter().enumerate() {
            assert_eq!(d.frames[f].layers.len(), 1);
            assert_eq!(&d.frames[f].layers[0].pixels, w);
        }
        assert_eq!(d.active_layer, 0);
        assert!(d.flatten().is_err(), "one opaque layer: nothing to flatten");
    }

    #[test]
    fn autocrop_bounds_span_all_frames_and_layers() {
        let mut d = CanvasDocument::new_canvas(10, 8, RgbaColor::TRANSPARENT).unwrap();
        assert!(d.autocrop().is_err(), "empty sprite");
        d.set_pixel(2, 3, RED);
        d.add_frame();
        d.manage_layer("create", "B").unwrap();
        d.manage_layer("hide", "B").unwrap();
        d.set_pixel(6, 5, BLUE);
        assert_eq!(d.content_bounds(), Some(Selection::rect(2, 3, 5, 3)));
        let r = d.autocrop().unwrap();
        assert_eq!(r, Selection::rect(2, 3, 5, 3));
        assert_eq!((d.width, d.height), (5, 3));
        assert_eq!(d.frames[0].layers[0].pixels[0], RED);
        assert_eq!(d.frames[1].layers[1].pixels[4 + 2 * 5], BLUE);
        assert!(d.frames.iter().all(|f| f.layers.iter().all(|l| l.pixels.len() == 15)));
        assert_eq!(d.origin, (2, 3));
        assert!(d.autocrop().is_err(), "nothing left to trim");
    }

    #[test]
    fn crop_moves_reference_and_undo_puts_it_back() {
        let mut s = StudioState::new();
        s.doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        s.reference = Some(ReferenceImage {
            path: "r".into(),
            width: 1,
            height: 1,
            pixels: vec![RED],
            x: 4,
            y: 4,
            opacity: 255,
            visible: true,
        });
        s.selection = Some(Selection::rect(2, 3, 4, 4));
        s.apply_crop_to_selection().unwrap();
        assert_eq!((s.doc.width, s.doc.height), (4, 4));
        assert_eq!(s.reference.as_ref().map(|r| (r.x, r.y)), Some((2, 1)));
        assert!(s.selection.is_none());
        assert!(s.undo());
        assert_eq!((s.doc.width, s.doc.height), (8, 8));
        assert_eq!(s.reference.as_ref().map(|r| (r.x, r.y)), Some((4, 4)));
        assert!(s.redo());
        assert_eq!(s.reference.as_ref().map(|r| (r.x, r.y)), Some((2, 1)));
    }

    #[test]
    fn crop_with_tilemap_layers_stays_on_the_tile_grid() {
        let mut d = CanvasDocument::new_canvas(16, 16, RgbaColor::TRANSPARENT).unwrap();
        d.add_tilemap_layer("Map", 4, 4).unwrap();
        let id = d.add_tile(Some(vec![RED; 16])).unwrap();
        d.set_tile(2, 1, id);
        assert!(d.crop(1, 0, 8, 8).is_err());
        d.crop(4, 4, 8, 8).unwrap();
        let grid = d.frames[0].layers[1].tiles.as_ref().unwrap();
        assert_eq!((grid.cols, grid.rows), (2, 2));
        assert_eq!(grid.get(1, 0), Some(id));
        assert_eq!(d.frames[0].layers[1].pixels[4], RED);
    }

    #[test]
    fn reverse_frames_keeps_tags_and_durations_with_their_frames() {
        let mut d = CanvasDocument::new_canvas(1, 1, RgbaColor::TRANSPARENT).unwrap();
        for _ in 1..6 {
            d.add_frame();
        }
        for i in 0..6 {
            d.frames[i].layers[0].pixels[0] = RgbaColor::rgb(i as u8, 0, 0);
        }
        d.set_frame_duration(1, Some(300)).unwrap();
        d.set_tag("inner", 1, 2, TagDirection::Forward).unwrap();
        d.set_tag("all", 0, 5, TagDirection::PingPong).unwrap();
        d.set_tag("outside", 5, 5, TagDirection::Forward).unwrap();
        d.set_tag("overlap", 3, 5, TagDirection::Forward).unwrap();

        d.reverse_frames(4, 1).unwrap();
        let order: Vec<u8> = d.frames.iter().map(|f| f.layers[0].pixels[0].r).collect();
        assert_eq!(order, vec![0, 4, 3, 2, 1, 5]);
        assert_eq!(d.frames[4].duration_ms, Some(300));
        let range = |n: &str| (d.tag(n).unwrap().from, d.tag(n).unwrap().to);
        assert_eq!(range("inner"), (3, 4));
        assert_eq!(range("all"), (0, 5));
        assert_eq!(range("outside"), (5, 5));
        assert_eq!(range("overlap"), (3, 5));
        assert!(d.reverse_frames(2, 2).is_err());
        assert!(d.reverse_frames(0, 6).is_err());
    }
}
