use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::blend::blend_pixel;
use super::layer::{with_opacity, Frame, Layer};
use super::palette::{Palette, RgbaColor};

pub const MIN_CANVAS_SIZE: u32 = 1;
pub const MAX_CANVAS_SIZE: u32 = 512;
pub const DEFAULT_CANVAS_WIDTH: u32 = 32;
pub const DEFAULT_CANVAS_HEIGHT: u32 = 32;
pub const DEFAULT_FPS: u32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    Rgba,
    Grayscale,
    Indexed,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Rgba => "RGBA",
            ColorMode::Grayscale => "Grayscale",
            ColorMode::Indexed => "Indexed",
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rgba" | "rgb" => Ok(ColorMode::Rgba),
            "grayscale" | "greyscale" | "gray" | "grey" => Ok(ColorMode::Grayscale),
            "indexed" | "palette" => Ok(ColorMode::Indexed),
            other => Err(format!("Unknown color mode '{}' (rgba, grayscale, indexed)", other)),
        }
    }
}

/// 16-step gray ramp used as the palette of new grayscale sprites.
pub fn grayscale_palette() -> Vec<RgbaColor> {
    (0..16u32)
        .map(|i| {
            let v = (i * 255 / 15) as u8;
            RgbaColor::rgb(v, v, v)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasDocument {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Frame>,
    pub active_frame: usize,
    pub active_layer: usize,
    pub palette: Palette,
    pub fps: u32,
    /// Grayscale and Indexed sprites constrain every color that gets drawn.
    #[serde(default)]
    pub color_mode: ColorMode,
    /// Tiles shared by every tilemap layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tileset: Option<super::tilemap::Tileset>,
    /// Named frame ranges ("idle", "walk").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<super::tags::AnimationTag>,
    /// Where this canvas's top-left sits relative to the canvas before any crops
    /// (session only). Undo/redo use it to keep the reference image aligned.
    #[serde(skip)]
    pub origin: (i32, i32),
}

impl Default for CanvasDocument {
    fn default() -> Self {
        Self {
            width: DEFAULT_CANVAS_WIDTH,
            height: DEFAULT_CANVAS_HEIGHT,
            frames: vec![Frame {
                layers: vec![Layer::new(
                    "Layer 1",
                    DEFAULT_CANVAS_WIDTH,
                    DEFAULT_CANVAS_HEIGHT,
                    RgbaColor::TRANSPARENT,
                )],
                duration_ms: None,
            }],
            active_frame: 0,
            active_layer: 0,
            palette: Palette::default(),
            fps: DEFAULT_FPS,
            color_mode: ColorMode::Rgba,
            tileset: None,
            tags: Vec::new(),
            origin: (0, 0),
        }
    }
}

impl CanvasDocument {
    pub fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
        if !(MIN_CANVAS_SIZE..=MAX_CANVAS_SIZE).contains(&width)
            || !(MIN_CANVAS_SIZE..=MAX_CANVAS_SIZE).contains(&height)
        {
            return Err(format!(
                "Canvas dimensions {}x{} out of bounds ({}..={})",
                width, height, MIN_CANVAS_SIZE, MAX_CANVAS_SIZE
            ));
        }
        Ok(())
    }

    pub fn new_canvas(width: u32, height: u32, bg_color: RgbaColor) -> Result<Self, String> {
        Self::validate_dimensions(width, height)?;
        Ok(Self {
            width,
            height,
            frames: vec![Frame {
                layers: vec![Layer::new("Layer 1", width, height, bg_color)],
                duration_ms: None,
            }],
            active_frame: 0,
            active_layer: 0,
            palette: Palette::default(),
            fps: DEFAULT_FPS,
            color_mode: ColorMode::Rgba,
            tileset: None,
            tags: Vec::new(),
            origin: (0, 0),
        })
    }

    pub fn resize(
        &mut self,
        new_width: u32,
        new_height: u32,
        fill_color: RgbaColor,
    ) -> Result<(), String> {
        Self::validate_dimensions(new_width, new_height)?;
        let old_w = self.width;
        let old_h = self.height;
        for frame in &mut self.frames {
            for layer in &mut frame.layers {
                layer.resize(old_w, old_h, new_width, new_height, fill_color);
            }
        }
        self.width = new_width;
        self.height = new_height;
        self.fit_tile_grids();
        Ok(())
    }

    pub fn active_layer_ref(&self) -> &Layer {
        &self.frames[self.active_frame].layers[self.active_layer]
    }

    pub fn active_layer_mut(&mut self) -> &mut Layer {
        &mut self.frames[self.active_frame].layers[self.active_layer]
    }

    /// Drop the editable text metadata while keeping its rendered pixels.
    pub fn rasterize_active_text_layer(&mut self) -> Result<(), String> {
        let layer = self.active_layer_mut();
        if layer.text.take().is_none() {
            return Err("The active layer is not an editable text layer".into());
        }
        Ok(())
    }

    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32
    }

    pub fn get_pixel(&self, x: i32, y: i32) -> Option<RgbaColor> {
        if !self.in_bounds(x, y) {
            return None;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        Some(self.active_layer_ref().pixels[idx])
    }

    /// Map a color into what this document's color mode can hold.
    pub fn constrain(&self, c: RgbaColor) -> RgbaColor {
        if c.a == 0 {
            return RgbaColor::TRANSPARENT;
        }
        match self.color_mode {
            ColorMode::Rgba => c,
            ColorMode::Grayscale => {
                let l = (0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32).round() as u8;
                RgbaColor::new(l, l, l, c.a)
            }
            ColorMode::Indexed => {
                let dist = |p: &RgbaColor| {
                    let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
                    d(p.r, c.r) + d(p.g, c.g) + d(p.b, c.b)
                };
                self.palette
                    .colors
                    .iter()
                    .filter(|p| p.a > 0)
                    .min_by_key(|p| dist(p))
                    .copied()
                    .unwrap_or(c)
            }
        }
    }

    /// Switch color mode, converting every existing pixel.
    pub fn set_color_mode(&mut self, mode: ColorMode) {
        self.color_mode = mode;
        if mode == ColorMode::Rgba {
            return;
        }
        let (width, height) = (self.width, self.height);
        let mut frames = std::mem::take(&mut self.frames);
        for frame in &mut frames {
            for layer in &mut frame.layers {
                for p in layer.pixels.iter_mut() {
                    *p = self.constrain(*p);
                }
                if let Some(text) = layer.text.as_mut() {
                    text.color = self.constrain(text.color);
                    layer.pixels = text.rasterize(width, height);
                }
            }
        }
        self.frames = frames;
        if let Some(mut ts) = self.tileset.take() {
            for p in ts.tiles.iter_mut().flatten() {
                *p = self.constrain(*p);
            }
            self.tileset = Some(ts);
            self.render_tilemaps();
        }
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, color: RgbaColor) -> bool {
        if !self.in_bounds(x, y) || self.is_tile_layer() || self.active_layer_ref().text.is_some() {
            return false;
        }
        let color = self.constrain(color);
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.active_layer_mut().pixels[idx] = color;
        true
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: RgbaColor) -> u32 {
        if self.is_tile_layer() || self.active_layer_ref().text.is_some() {
            return 0;
        }
        let color = self.constrain(color);
        let x0 = (x as i64).max(0);
        let y0 = (y as i64).max(0);
        let x1 = (x as i64 + w as i64).min(self.width as i64);
        let y1 = (y as i64 + h as i64).min(self.height as i64);

        if x0 >= x1 || y0 >= y1 {
            return 0;
        }

        let width = self.width as usize;
        let pixels = &mut self.active_layer_mut().pixels;
        let mut written: u32 = 0;

        for py in y0..y1 {
            let row = (py as usize) * width;
            for px in x0..x1 {
                pixels[row + px as usize] = color;
                written += 1;
            }
        }
        written
    }

    // Iterative 4-connected BFS flood-fill recoloring at enqueue time to bound queue length.
    pub fn flood_fill(&mut self, x: i32, y: i32, color: RgbaColor) -> Result<u32, String> {
        if !self.in_bounds(x, y) {
            return Err(format!(
                "Coordinates ({}, {}) are out of bounds for {}x{} canvas",
                x, y, self.width, self.height
            ));
        }

        if self.is_tile_layer() || self.active_layer_ref().text.is_some() {
            return Err("Convert the active special layer to pixels before painting".into());
        }
        let color = self.constrain(color);
        let width = self.width;
        let height = self.height;
        let ux = x as u32;
        let uy = y as u32;
        let pixels = &mut self.active_layer_mut().pixels;
        let start_idx = (uy as usize) * (width as usize) + (ux as usize);
        let target = pixels[start_idx];

        if target == color {
            return Ok(0);
        }

        pixels[start_idx] = color;
        let mut queue = VecDeque::new();
        queue.push_back((ux, uy));
        let mut count: u32 = 1;

        while let Some((cx, cy)) = queue.pop_front() {
            if cx > 0 {
                let nx = cx - 1;
                let idx = (cy as usize) * (width as usize) + (nx as usize);
                if pixels[idx] == target {
                    pixels[idx] = color;
                    count += 1;
                    queue.push_back((nx, cy));
                }
            }
            if cx + 1 < width {
                let nx = cx + 1;
                let idx = (cy as usize) * (width as usize) + (nx as usize);
                if pixels[idx] == target {
                    pixels[idx] = color;
                    count += 1;
                    queue.push_back((nx, cy));
                }
            }
            if cy > 0 {
                let ny = cy - 1;
                let idx = (ny as usize) * (width as usize) + (cx as usize);
                if pixels[idx] == target {
                    pixels[idx] = color;
                    count += 1;
                    queue.push_back((cx, ny));
                }
            }
            if cy + 1 < height {
                let ny = cy + 1;
                let idx = (ny as usize) * (width as usize) + (cx as usize);
                if pixels[idx] == target {
                    pixels[idx] = color;
                    count += 1;
                    queue.push_back((cx, ny));
                }
            }
        }

        Ok(count)
    }

    pub fn manage_layer(&mut self, action: &str, name: &str) -> Result<String, String> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err("Layer name cannot be empty".to_string());
        }

        let normalized = action.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "create" | "add" => {
                if self.frames[0].layers.iter().any(|l| l.name == trimmed_name) {
                    return Err(format!("Layer '{}' already exists", trimmed_name));
                }
                for frame in &mut self.frames {
                    frame.layers.push(Layer::new(
                        trimmed_name,
                        self.width,
                        self.height,
                        RgbaColor::TRANSPARENT,
                    ));
                }
                self.active_layer = self.frames[0].layers.len() - 1;
                Ok(format!("Created layer '{}'", trimmed_name))
            }
            "select" | "switch" | "activate" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                self.active_layer = idx;
                Ok(format!("Selected layer '{}'", trimmed_name))
            }
            "toggle_visibility" | "toggle" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                let new_vis = !self.frames[0].layers[idx].visible;
                for frame in &mut self.frames {
                    frame.layers[idx].visible = new_vis;
                }
                Ok(format!(
                    "Layer '{}' visibility set to {}",
                    trimmed_name, new_vis
                ))
            }
            "show" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                for frame in &mut self.frames {
                    frame.layers[idx].visible = true;
                }
                Ok(format!("Layer '{}' shown", trimmed_name))
            }
            "hide" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                for frame in &mut self.frames {
                    frame.layers[idx].visible = false;
                }
                Ok(format!("Layer '{}' hidden", trimmed_name))
            }
            "delete" | "remove" => {
                if self.frames[0].layers.len() <= 1 {
                    return Err("Cannot delete the last remaining layer".to_string());
                }
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                for frame in &mut self.frames {
                    frame.layers.remove(idx);
                }
                self.active_layer = self.active_layer.min(self.frames[0].layers.len() - 1);
                Ok(format!("Deleted layer '{}'", trimmed_name))
            }
            "lock" | "unlock" | "toggle_lock" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                let locked = match normalized.as_str() {
                    "lock" => true,
                    "unlock" => false,
                    _ => !self.frames[0].layers[idx].locked,
                };
                for frame in &mut self.frames {
                    frame.layers[idx].locked = locked;
                }
                Ok(format!("Layer '{}' {}", trimmed_name, if locked { "locked" } else { "unlocked" }))
            }
            "duplicate" | "dup" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                self.active_layer = idx;
                let new_name = self.duplicate_layer()?;
                Ok(format!("Duplicated '{}' as '{}'", trimmed_name, new_name))
            }
            "move_up" | "up" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                self.active_layer = idx;
                self.move_layer(1)?;
                Ok(format!("Moved layer '{}' up", trimmed_name))
            }
            "move_down" | "down" => {
                let idx = self.frames[0]
                    .layers
                    .iter()
                    .position(|l| l.name == trimmed_name)
                    .ok_or_else(|| format!("Layer '{}' not found", trimmed_name))?;
                self.active_layer = idx;
                self.move_layer(-1)?;
                Ok(format!("Moved layer '{}' down", trimmed_name))
            }
            _ => Err(format!("Unsupported layer action: '{}'", action.trim())),
        }
    }

    /// Set a layer's opacity (0..=255) on every frame.
    pub fn set_layer_opacity(&mut self, idx: usize, opacity: u8) -> Result<(), String> {
        if idx >= self.frames[0].layers.len() {
            return Err(format!("Layer index {} out of range", idx));
        }
        for frame in &mut self.frames {
            frame.layers[idx].opacity = opacity;
        }
        Ok(())
    }

    /// Set a layer's blend mode on every frame.
    pub fn set_layer_blend(&mut self, idx: usize, mode: super::blend::BlendMode) -> Result<(), String> {
        if idx >= self.frames[0].layers.len() {
            return Err(format!("Layer index {} out of range", idx));
        }
        for frame in &mut self.frames {
            frame.layers[idx].blend = mode;
        }
        Ok(())
    }

    /// Move the active layer up (+1) or down (-1) in the stack across all frames.
    pub fn move_layer(&mut self, delta: isize) -> Result<(), String> {
        let idx = self.active_layer;
        let next = idx as isize + delta;
        if next < 0 || next >= self.frames[0].layers.len() as isize {
            return Err("Layer is already at the edge of the stack".to_string());
        }
        let next = next as usize;
        for frame in &mut self.frames {
            frame.layers.swap(idx, next);
        }
        self.active_layer = next;
        Ok(())
    }

    /// Duplicate the active layer across all frames and select the copy.
    pub fn duplicate_layer(&mut self) -> Result<String, String> {
        let idx = self.active_layer;
        let base_name = self.frames[0].layers[idx].name.clone();
        let mut candidate = format!("{} copy", base_name);
        let mut n = 2u32;
        while self.frames[0].layers.iter().any(|l| l.name == candidate) {
            candidate = format!("{} copy {}", base_name, n);
            n += 1;
        }
        let insert_idx = idx + 1;
        for frame in &mut self.frames {
            let mut cloned = frame.layers[idx].clone();
            cloned.name = candidate.clone();
            frame.layers.insert(insert_idx, cloned);
        }
        self.active_layer = insert_idx;
        Ok(format!("Duplicated layer '{}'", candidate))
    }

    /// Composite the active layer down onto the layer directly below it across all frames.
    /// The result looks like the two layers did: both opacities are baked in and a
    /// hidden layer contributes nothing (if both are hidden, they merge as if shown
    /// and the result stays hidden, so no pixels are lost).
    pub fn merge_layer_down(&mut self) -> Result<String, String> {
        let idx = self.active_layer;
        if idx == 0 {
            return Err("No layer below to merge into".to_string());
        }
        if self.frames[0].layers[idx].tiles.is_some() || self.frames[0].layers[idx - 1].tiles.is_some() {
            return Err("Cannot merge tilemap layers".to_string());
        }
        if self.frames[0].layers[idx - 1].locked {
            return Err("Target layer below is locked".to_string());
        }
        let merged_name = self.frames[0].layers[idx - 1].name.clone();
        let mut frames = std::mem::take(&mut self.frames);
        for frame in &mut frames {
            let top = frame.layers.remove(idx);
            let below = &mut frame.layers[idx - 1];
            let both_hidden = !top.visible && !below.visible;
            let (show_below, show_top) = if both_hidden { (true, true) } else { (below.visible, top.visible) };
            for (dst, &src) in below.pixels.iter_mut().zip(top.pixels.iter()) {
                let b = if show_below { with_opacity(*dst, below.opacity) } else { RgbaColor::TRANSPARENT };
                let t = if show_top { with_opacity(src, top.opacity) } else { RgbaColor::TRANSPARENT };
                *dst = self.constrain(blend_pixel(b, t, top.blend));
            }
            below.text = None;
            below.opacity = 255;
            below.visible = !both_hidden;
        }
        self.frames = frames;
        self.active_layer = idx - 1;
        Ok(format!("Merged into '{}'", merged_name))
    }

    pub fn add_frame(&mut self) {
        let layers = self.frames[0]
            .layers
            .iter()
            .map(|l| Layer {
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity,
                locked: l.locked,
                blend: l.blend,
                tiles: l.tiles.as_ref().map(|g| super::tilemap::TileGrid::new(g.cols, g.rows)),
                text: None,
                pixels: vec![
                    RgbaColor::TRANSPARENT;
                    (self.width as usize).saturating_mul(self.height as usize)
                ],
            })
            .collect();
        let insert_idx = self.active_frame + 1;
        self.frames.insert(insert_idx, Frame { layers, duration_ms: None });
        self.tags_frame_inserted_after(self.active_frame);
        self.active_frame = insert_idx;
    }

    pub fn duplicate_frame(&mut self) {
        let cloned = self.frames[self.active_frame].clone();
        let insert_idx = self.active_frame + 1;
        self.frames.insert(insert_idx, cloned);
        self.tags_frame_inserted_after(self.active_frame);
        self.active_frame = insert_idx;
    }

    pub fn delete_frame(&mut self) -> Result<(), String> {
        if self.frames.len() <= 1 {
            return Err("Cannot delete the last remaining frame".to_string());
        }
        self.frames.remove(self.active_frame);
        self.tags_frame_deleted(self.active_frame);
        self.active_frame = self.active_frame.min(self.frames.len() - 1);
        Ok(())
    }

    pub fn select_frame(&mut self, idx: usize) -> Result<(), String> {
        if idx >= self.frames.len() {
            return Err(format!(
                "Frame index {} out of range (0..{})",
                idx,
                self.frames.len()
            ));
        }
        self.active_frame = idx;
        Ok(())
    }

    pub fn move_frame(&mut self, delta: isize) -> Result<(), String> {
        let idx = self.active_frame;
        let next = idx as isize + delta;
        if next < 0 || next >= self.frames.len() as isize {
            return Err("Frame is already at the edge of the timeline".to_string());
        }
        let next = next as usize;
        self.frames.swap(idx, next);
        self.active_frame = next;
        Ok(())
    }

    pub fn set_fps(&mut self, fps: u32) {
        self.fps = fps.clamp(1, 24);
    }

    pub fn composite_pixel(&self, frame_idx: usize, x: i32, y: i32) -> Option<RgbaColor> {
        if frame_idx >= self.frames.len() || !self.in_bounds(x, y) {
            return None;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        let mut out = RgbaColor::TRANSPARENT;
        for layer in &self.frames[frame_idx].layers {
            if layer.visible {
                out = blend_pixel(out, with_opacity(layer.pixels[idx], layer.opacity), layer.blend);
            }
        }
        Some(out)
    }

    pub fn composite_frame(&self, frame_idx: usize) -> Result<Vec<RgbaColor>, String> {
        if frame_idx >= self.frames.len() {
            return Err(format!(
                "Frame index {} out of range (0..{})",
                frame_idx,
                self.frames.len()
            ));
        }
        let len = (self.width as usize).saturating_mul(self.height as usize);
        let mut out = vec![RgbaColor::TRANSPARENT; len];
        for layer in &self.frames[frame_idx].layers {
            if !layer.visible {
                continue;
            }
            for (dst, &src) in out.iter_mut().zip(layer.pixels.iter()) {
                *dst = blend_pixel(*dst, with_opacity(src, layer.opacity), layer.blend);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_bounds_and_resize() {
        assert!(CanvasDocument::new_canvas(0, 16, RgbaColor::TRANSPARENT).is_err());
        assert!(CanvasDocument::new_canvas(513, 16, RgbaColor::TRANSPARENT).is_err());

        let mut doc = CanvasDocument::new_canvas(4, 4, RgbaColor::BLACK).unwrap();
        assert_eq!(doc.get_pixel(0, 0), Some(RgbaColor::BLACK));
        doc.set_pixel(1, 1, RgbaColor::WHITE);
        doc.resize(6, 6, RgbaColor::TRANSPARENT).unwrap();
        assert_eq!(doc.get_pixel(1, 1), Some(RgbaColor::WHITE));
        assert_eq!(doc.get_pixel(5, 5), Some(RgbaColor::TRANSPARENT));
    }

    #[test]
    fn fill_rect_and_flood_fill_boundaries() {
        let mut doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        let blue = RgbaColor::rgb(0, 0, 255);
        assert_eq!(doc.fill_rect(-2, -2, 4, 4, red), 4);
        assert_eq!(doc.get_pixel(0, 0), Some(red));
        assert_eq!(doc.get_pixel(1, 1), Some(red));
        assert_eq!(doc.get_pixel(2, 2), Some(RgbaColor::TRANSPARENT));

        assert!(doc.flood_fill(-1, 0, blue).is_err());
        assert_eq!(doc.flood_fill(0, 0, red).unwrap(), 0);
        assert_eq!(doc.flood_fill(0, 0, blue).unwrap(), 4);
        assert_eq!(doc.flood_fill(7, 7, red).unwrap(), 60);
    }

    #[test]
    fn layer_management_and_alpha_compositing() {
        let mut doc = CanvasDocument::new_canvas(2, 2, RgbaColor::rgb(0, 0, 255)).unwrap();
        assert!(doc.manage_layer("delete", "Layer 1").is_err());
        doc.manage_layer("create", "Overlay").unwrap();
        assert_eq!(doc.active_layer, 1);
        doc.set_pixel(0, 0, RgbaColor::new(255, 0, 0, 128));
        let comp = doc.composite_frame(0).unwrap();
        assert_eq!(comp[0], RgbaColor::new(128, 0, 127, 255));

        doc.manage_layer("hide", "Overlay").unwrap();
        let comp_hidden = doc.composite_frame(0).unwrap();
        assert_eq!(comp_hidden[0], RgbaColor::rgb(0, 0, 255));
    }

    #[test]
    fn move_duplicate_and_merge_layers_and_frames() {
        let mut doc = CanvasDocument::new_canvas(2, 2, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        let blue = RgbaColor::rgb(0, 0, 255);
        doc.set_pixel(0, 0, blue);
        doc.manage_layer("create", "Top").unwrap();
        doc.set_pixel(1, 1, red);

        // Move Top down -> becomes index 0
        doc.move_layer(-1).unwrap();
        assert_eq!(doc.active_layer, 0);
        assert_eq!(doc.frames[0].layers[0].name, "Top");
        assert!(doc.move_layer(-1).is_err());

        // Move back up and duplicate
        doc.move_layer(1).unwrap();
        assert_eq!(doc.active_layer, 1);
        doc.duplicate_layer().unwrap();
        assert_eq!(doc.frames[0].layers.len(), 3);
        assert_eq!(doc.active_layer, 2);

        // Merge down twice
        doc.merge_layer_down().unwrap();
        doc.merge_layer_down().unwrap();
        assert_eq!(doc.frames[0].layers.len(), 1);
        assert_eq!(doc.get_pixel(0, 0), Some(blue));
        assert_eq!(doc.get_pixel(1, 1), Some(red));

        // Frame reorder
        doc.add_frame();
        assert_eq!(doc.active_frame, 1);
        doc.set_pixel(0, 0, red);
        doc.move_frame(-1).unwrap();
        assert_eq!(doc.active_frame, 0);
        assert_eq!(doc.get_pixel(0, 0), Some(red));
    }
}
