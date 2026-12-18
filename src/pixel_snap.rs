//! Turn a pixel-art-ish PNG into a small, crisp, palette-limited Pivxel sprite.
//!
//! The snapper intentionally uses no smoothing: it averages each source cell into
//! a target pixel, extracts a compact palette from those pixels, then remaps every
//! pixel to its nearest palette color. This makes AI-generated "pixel style" art
//! land on a real integer grid with a deliberate palette.

use std::path::Path;

use crate::canvas::reference::load_png_pixels;
use crate::canvas::{CanvasDocument, Frame, Layer, Palette, RgbaColor, MAX_CANVAS_SIZE};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<RgbaColor>,
}

impl SnapImage {
    pub fn load(path: &Path) -> Result<Self, String> {
        let (width, height, pixels) = load_png_pixels(path)?;
        if width == 0 || height == 0 {
            return Err("The image is empty".into());
        }
        Ok(Self { width, height, pixels })
    }
}

fn average_cell(img: &SnapImage, tx: u32, ty: u32, out_w: u32, out_h: u32) -> RgbaColor {
    let x0 = (tx as u64 * img.width as u64 / out_w as u64) as u32;
    let x1 = (((tx + 1) as u64 * img.width as u64 / out_w as u64) as u32).max(x0 + 1).min(img.width);
    let y0 = (ty as u64 * img.height as u64 / out_h as u64) as u32;
    let y1 = (((ty + 1) as u64 * img.height as u64 / out_h as u64) as u32).max(y0 + 1).min(img.height);

    let mut r = 0u64;
    let mut g = 0u64;
    let mut b = 0u64;
    let mut a = 0u64;
    let mut samples = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = img.pixels[(y * img.width + x) as usize];
            let alpha = p.a as u64;
            r += p.r as u64 * alpha;
            g += p.g as u64 * alpha;
            b += p.b as u64 * alpha;
            a += alpha;
            samples += 1;
        }
    }
    if a == 0 {
        RgbaColor::TRANSPARENT
    } else {
        RgbaColor::new(
            (r / a).min(255) as u8,
            (g / a).min(255) as u8,
            (b / a).min(255) as u8,
            (a / samples.max(1)).min(255) as u8,
        )
    }
}

fn color_distance(a: RgbaColor, b: RgbaColor) -> u32 {
    let alpha = (a.a as i32 - b.a as i32).unsigned_abs();
    let dr = a.r as i32 - b.r as i32;
    let dg = a.g as i32 - b.g as i32;
    let db = a.b as i32 - b.b as i32;
    (dr * dr + dg * dg + db * db) as u32 + alpha * alpha * 2
}

/// Deterministically choose the most useful colors by coarse histogram, then
/// fill any remaining slots with the most distant observed colors.
fn extract_palette(pixels: &[RgbaColor], max_colors: usize) -> Vec<RgbaColor> {
    let max_colors = max_colors.clamp(2, 64);
    let mut buckets = std::collections::HashMap::<(u8, u8, u8, u8), (u32, RgbaColor)>::new();
    for &p in pixels {
        if p.a < 8 { continue; }
        let key = (p.r / 16, p.g / 16, p.b / 16, p.a / 16);
        let entry = buckets.entry(key).or_insert((0, p));
        entry.0 += 1;
    }
    let mut ranked: Vec<_> = buckets.into_values().collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let mut palette = Vec::new();
    if pixels.iter().any(|p| p.a < 255) {
        palette.push(RgbaColor::TRANSPARENT);
    }
    for (_, p) in ranked {
        if palette.len() >= max_colors { break; }
        if !palette.iter().any(|q| color_distance(*q, p) < 64) {
            palette.push(p);
        }
    }
    if palette.len() < max_colors {
        let mut candidates: Vec<RgbaColor> = pixels.iter().copied().filter(|p| p.a >= 8).collect();
        candidates.sort_by_key(|p| std::cmp::Reverse(p.r as u32 + p.g as u32 + p.b as u32));
        for p in candidates {
            if palette.len() >= max_colors { break; }
            if !palette.iter().any(|q| color_distance(*q, p) < 256) {
                palette.push(p);
            }
        }
    }
    if palette.is_empty() { palette.push(RgbaColor::TRANSPARENT); }
    palette
}

pub fn build_document(img: &SnapImage, width: u32, height: u32, max_colors: usize) -> Result<CanvasDocument, String> {
    CanvasDocument::validate_dimensions(width, height)
        .map_err(|_| format!("Target size must be between 1 and {} pixels per side", MAX_CANVAS_SIZE))?;
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.push(average_cell(img, x, y, width, height));
        }
    }
    let palette = extract_palette(&pixels, max_colors);
    for p in &mut pixels {
        if p.a < 8 { *p = RgbaColor::TRANSPARENT; continue; }
        if let Some(best) = palette.iter().min_by_key(|q| color_distance(**q, *p)) {
            *p = *best;
        }
    }
    let mut doc = CanvasDocument::new_canvas(width, height, RgbaColor::TRANSPARENT)?;
    doc.palette = Palette { colors: palette };
    doc.frames[0] = Frame {
        layers: vec![Layer { name: "Snapped artwork".into(), visible: true, pixels, opacity: 255, locked: false, blend: Default::default(), tiles: None, text: None }],
        duration_ms: None,
    };
    Ok(doc)
}
