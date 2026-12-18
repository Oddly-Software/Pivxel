use serde::{Deserialize, Serialize};

use super::blend::BlendMode;
use super::palette::RgbaColor;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub pixels: Vec<RgbaColor>,
    /// 0..=255, applied when compositing.
    #[serde(default = "full_opacity")]
    pub opacity: u8,
    /// Locked layers ignore the drawing tools.
    #[serde(default)]
    pub locked: bool,
    /// How the layer mixes with the layers under it (missing = Normal).
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend: BlendMode,
    /// Set on tilemap layers: which tile sits in each cell. `pixels` is
    /// then rendered from these cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<super::tilemap::TileGrid>,
    /// Editable bitmap text. `pixels` stores its crisp raster preview so older
    /// project readers can still display the layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextObject>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextObject {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub color: RgbaColor,
    /// Legacy whole-number scale retained for older project readers.
    #[serde(default = "default_text_scale")]
    pub scale: u8,
    /// Current scale in tenths (10 = 1x); absent on older projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_tenths: Option<u16>,
    /// Optional compact font; older projects keep the standard 5x7 font.
    #[serde(default, skip_serializing_if = "TextFont::is_standard")]
    pub font: TextFont,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFont {
    #[default]
    Standard,
    Compact,
}

impl TextFont {
    pub fn is_standard(font: &Self) -> bool { *font == Self::Standard }

    pub fn metrics(self) -> (i32, i32, i32) {
        match self {
            Self::Standard => (crate::ui::font::CHAR_ADVANCE, crate::ui::font::LINE_HEIGHT, crate::ui::font::GLYPH_H),
            Self::Compact => (crate::ui::font::COMPACT_CHAR_ADVANCE, crate::ui::font::COMPACT_LINE_HEIGHT, crate::ui::font::COMPACT_GLYPH_H),
        }
    }
}

fn default_text_scale() -> u8 { 1 }

impl TextObject {
    pub fn new(text: impl Into<String>, x: i32, y: i32, color: RgbaColor) -> Self {
        Self { text: text.into(), x, y, color, scale: 1, scale_tenths: Some(10), font: TextFont::Standard }
    }

    pub fn scale_tenths(&self) -> u16 {
        self.scale_tenths.unwrap_or(self.scale.clamp(1, 8) as u16 * 10).clamp(1, 80)
    }

    pub fn set_scale_tenths(&mut self, scale: u16) {
        let scale = scale.clamp(1, 80);
        self.scale_tenths = Some(scale);
        self.scale = ((scale + 5) / 10).clamp(1, 8) as u8;
    }

    pub fn char_advance(&self) -> i32 { self.font.metrics().0 }
    pub fn line_height(&self) -> i32 { self.font.metrics().1 }
    pub fn glyph_height(&self) -> i32 { self.font.metrics().2 }

    pub fn scale_length(&self, pixels: i32) -> i32 {
        ((pixels.max(0) * self.scale_tenths() as i32 + 9) / 10).max(if pixels > 0 { 1 } else { 0 })
    }

    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let lines: Vec<&str> = self.text.split('\n').collect();
        let width = self.scale_length(lines.iter().map(|line| line.chars().count() as i32)
            .max().unwrap_or(0) * self.char_advance());
        let height = if lines.is_empty() { 0 } else {
            self.scale_length((lines.len() as i32 - 1) * self.line_height() + self.glyph_height())
        };
        (self.x, self.y, width.max(0), height.max(0))
    }

    /// Render the bitmap font with nearest-neighbor scaling. For subpixel sizes,
    /// occupied source pixels collapse into fewer canvas pixels.
    pub fn rasterize(&self, width: u32, height: u32) -> Vec<RgbaColor> {
        let mut pixels = vec![RgbaColor::TRANSPARENT; (width as usize).saturating_mul(height as usize)];
        if self.text.is_empty() || width == 0 || height == 0 { return pixels; }
        let lines: Vec<&str> = self.text.split('\n').collect();
        let (char_advance, line_height, glyph_height) = self.font.metrics();
        let base_w = lines.iter().map(|line| line.chars().count() as i32).max().unwrap_or(0)
            * char_advance;
        let base_h = (lines.len() as i32 - 1) * line_height + glyph_height;
        let scale_tenths = self.scale_tenths();
        let out_w = self.scale_length(base_w);
        let out_h = self.scale_length(base_h);
        let mut source = vec![false; (base_w as usize).saturating_mul(base_h as usize)];
        let mut cx = 0;
        let mut cy = 0;
        for ch in self.text.chars() {
            if ch == '\n' {
                cx = 0;
                cy += line_height;
                continue;
            }
            let mut put_glyph_pixel = |gx: i32, gy: i32, color: RgbaColor| {
                if color.a > 0 {
                    let px = cx + gx;
                    let py = cy + gy;
                    if px >= 0 && px < base_w && py >= 0 && py < base_h {
                        source[py as usize * base_w as usize + px as usize] = true;
                    }
                }
            };
            match self.font {
                TextFont::Standard => crate::ui::font::draw_text_into(0, 0, &ch.to_string(), self.color, &mut put_glyph_pixel),
                TextFont::Compact => crate::ui::font::draw_compact_text_into(0, 0, &ch.to_string(), self.color, &mut put_glyph_pixel),
            }
            cx += char_advance;
        }

        for oy in 0..out_h {
            for ox in 0..out_w {
                let filled = if scale_tenths >= 10 {
                    let sx = (((ox * 2 + 1) * 10) / (scale_tenths as i32 * 2)).clamp(0, base_w - 1);
                    let sy = (((oy * 2 + 1) * 10) / (scale_tenths as i32 * 2)).clamp(0, base_h - 1);
                    source[sy as usize * base_w as usize + sx as usize]
                } else {
                    let sx0 = ox * 10 / scale_tenths as i32;
                    let sx1 = ((ox + 1) * 10 + scale_tenths as i32 - 1) / scale_tenths as i32;
                    let sy0 = oy * 10 / scale_tenths as i32;
                    let sy1 = ((oy + 1) * 10 + scale_tenths as i32 - 1) / scale_tenths as i32;
                    let mut occupied = false;
                    for sy in sy0.max(0)..sy1.min(base_h) {
                        for sx in sx0.max(0)..sx1.min(base_w) {
                            if source[sy as usize * base_w as usize + sx as usize] {
                                occupied = true;
                                break;
                            }
                        }
                        if occupied { break; }
                    }
                    occupied
                };
                let px = self.x + ox;
                let py = self.y + oy;
                if filled && px >= 0 && px < width as i32 && py >= 0 && py < height as i32 {
                    pixels[py as usize * width as usize + px as usize] = self.color;
                }
            }
        }
        pixels
    }
}

fn full_opacity() -> u8 {
    255
}

/// Scale a color's alpha by a layer opacity.
pub fn with_opacity(c: RgbaColor, opacity: u8) -> RgbaColor {
    if opacity == 255 {
        return c;
    }
    RgbaColor { a: ((c.a as u32 * opacity as u32 + 127) / 255) as u8, ..c }
}

impl Layer {
    pub fn new(name: impl Into<String>, width: u32, height: u32, fill: RgbaColor) -> Self {
        let len = (width as usize).saturating_mul(height as usize);
        Self {
            name: name.into(),
            visible: true,
            pixels: vec![fill; len],
            opacity: 255,
            locked: false,
            blend: BlendMode::Normal,
            tiles: None,
            text: None,
        }
    }

    pub fn resize(
        &mut self,
        old_width: u32,
        old_height: u32,
        new_width: u32,
        new_height: u32,
        fill: RgbaColor,
    ) {
        let new_len = (new_width as usize).saturating_mul(new_height as usize);
        let mut next = vec![fill; new_len];
        let copy_w = old_width.min(new_width) as usize;
        let copy_h = old_height.min(new_height) as usize;

        for y in 0..copy_h {
            let src_row = y * old_width as usize;
            let dst_row = y * new_width as usize;
            next[dst_row..dst_row + copy_w]
                .copy_from_slice(&self.pixels[src_row..src_row + copy_w]);
        }

        self.pixels = next;
        if let Some(text) = &self.text {
            self.pixels = text.rasterize(new_width, new_height);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub layers: Vec<Layer>,
    /// Overrides 1/FPS for this frame, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
}

// Porter-Duff source-over compositing for straight RGBA colors.
pub fn blend_over(dst: RgbaColor, src: RgbaColor) -> RgbaColor {
    if src.a == 0 {
        return dst;
    }
    if src.a == 255 || dst.a == 0 {
        return src;
    }

    let sa = src.a as f32 / 255.0;
    let da = dst.a as f32 / 255.0;
    let inv_sa = 1.0 - sa;
    let out_a = sa + da * inv_sa;

    if out_a <= 0.0 {
        return RgbaColor::TRANSPARENT;
    }

    let r = (src.r as f32 * sa + dst.r as f32 * da * inv_sa) / out_a;
    let g = (src.g as f32 * sa + dst.g as f32 * da * inv_sa) / out_a;
    let b = (src.b as f32 * sa + dst.b as f32 * da * inv_sa) / out_a;

    RgbaColor {
        r: r.round().clamp(0.0, 255.0) as u8,
        g: g.round().clamp(0.0, 255.0) as u8,
        b: b.round().clamp(0.0, 255.0) as u8,
        a: (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}
