//! Renders what an AI client needs to *see*: the canvas scaled up with a pixel
//! grid, coordinate rulers, optional reference image (underneath or side by
//! side) and several frames in one image.

use crate::canvas::reference::under;
use crate::canvas::tiled::repeat_pixels;
use crate::canvas::{RgbaColor, StudioState, TiledMode};
use crate::export::encode_rgba_png;
use crate::ui::font::{draw_text_into, measure_text, GLYPH_H};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceMode {
    Off,
    Under,
    Side,
}

/// Which neighbouring frames to ghost under each frame (onion skin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnionMode {
    Off,
    Prev,
    Next,
    Both,
}

/// Ghost tints: previous frame red, next frame blue (the editor's default).
const ONION_PREV: (u8, u8, u8) = (255, 70, 100);
const ONION_NEXT: (u8, u8, u8) = (60, 150, 255);

/// Render each frame as a 2.5D sprite stack (layers = Z slices) at these angles.
#[derive(Clone, Debug)]
pub struct StackPreview {
    pub angles: Vec<f32>,
    pub step: u32,
    pub depth_shade: bool,
    pub rotsprite: bool,
}

#[derive(Clone, Debug)]
pub struct PreviewOptions {
    /// Frames to show, in order.
    pub frames: Vec<usize>,
    /// Pixel scale; None picks one automatically.
    pub scale: Option<u32>,
    pub grid: bool,
    pub rulers: bool,
    pub reference: ReferenceMode,
    /// None = checkerboard.
    pub background: Option<RgbaColor>,
    /// Panels per row before wrapping.
    pub columns: u32,
    /// Show only this layer (by index) instead of the composite.
    pub layer: Option<usize>,
    /// Ghost neighbouring frames under each frame.
    pub onion: OnionMode,
    /// Repeat each frame around itself (tiled mode) to check seams.
    pub tiled: TiledMode,
    /// Render as 2.5D sprite stack(s) instead of flat 2D composite.
    pub stack: Option<StackPreview>,
}

pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub png: Vec<u8>,
}

const MAX_SIDE: u32 = 1600;
const TEXT_SCALE: i32 = 2;
const PAD: i32 = 6;
const GAP: i32 = 16;
const PAGE_BG: RgbaColor = RgbaColor::new(36, 34, 44, 255);
const TEXT: RgbaColor = RgbaColor::new(230, 226, 240, 255);
const TEXT_DIM: RgbaColor = RgbaColor::new(150, 146, 166, 255);

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<RgbaColor>,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![PAGE_BG; (w * h) as usize] }
    }
    fn put(&mut self, x: i32, y: i32, c: RgbaColor) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || c.a == 0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        self.px[i] = crate::canvas::blend_over(self.px[i], c);
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: RgbaColor) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, c);
            }
        }
    }
    fn text(&mut self, x: i32, y: i32, s: &str, c: RgbaColor) {
        draw_text_into(0, 0, s, c, |gx, gy, col| {
            self.rect(x + gx * TEXT_SCALE, y + gy * TEXT_SCALE, TEXT_SCALE, TEXT_SCALE, col)
        });
    }
}

fn text_w(s: &str) -> i32 {
    measure_text(s) * TEXT_SCALE
}
const TEXT_H: i32 = GLYPH_H * TEXT_SCALE;

struct PanelSrc {
    title: String,
    w: u32,
    h: u32,
    pixels: Vec<RgbaColor>,
    /// Ruler labels repeat with this period (the canvas size when tiled).
    period: (u32, u32),
}

fn label_step(size: u32, scale: u32) -> u32 {
    let need = (text_w(&size.to_string()) + 6) as u32;
    [1u32, 2, 4, 8, 16, 32, 64, 128, 256]
        .into_iter()
        .find(|s| s * scale >= need)
        .unwrap_or(512)
}

fn ruler_w(p: &PanelSrc) -> i32 {
    text_w(&p.h.saturating_sub(1).to_string()) + 6
}

fn panel_size(p: &PanelSrc, s: u32, rulers: bool) -> (i32, i32) {
    let (rl, rt) = if rulers { (ruler_w(p), TEXT_H + 4) } else { (0, 0) };
    let title = TEXT_H + 6;
    (rl + (p.w * s) as i32 + 2, title + rt + (p.h * s) as i32 + 2)
}

fn draw_panel(cv: &mut Canvas, ox: i32, oy: i32, p: &PanelSrc, s: u32, o: &PreviewOptions) {
    let (rl, rt) = if o.rulers { (ruler_w(p), TEXT_H + 4) } else { (0, 0) };
    let title_h = TEXT_H + 6;
    cv.text(ox, oy, &p.title, TEXT);
    let ix = ox + rl + 1;
    let iy = oy + title_h + rt + 1;
    let si = s as i32;

    // Frame
    cv.rect(ix - 1, iy - 1, (p.w * s) as i32 + 2, (p.h * s) as i32 + 2, RgbaColor::new(10, 10, 14, 255));

    // Pixels over background
    let light = RgbaColor::new(204, 200, 212, 255);
    let dark = RgbaColor::new(168, 164, 178, 255);
    let chk = (si / 2).max(4);
    for py in 0..p.h as i32 {
        for px in 0..p.w as i32 {
            let c = p.pixels[(py as u32 * p.w + px as u32) as usize];
            for sy in 0..si {
                for sx in 0..si {
                    let (x, y) = (ix + px * si + sx, iy + py * si + sy);
                    let bg = o.background.unwrap_or_else(|| {
                        if ((px * si + sx) / chk + (py * si + sy) / chk) % 2 == 0 { light } else { dark }
                    });
                    cv.put(x, y, bg);
                    cv.put(x, y, c);
                }
            }
        }
    }

    // Grid: faint every pixel, strong every 8.
    if o.grid && s >= 4 {
        let minor = RgbaColor::new(0, 0, 0, 46);
        let major = RgbaColor::new(0, 0, 0, 120);
        for gx in 1..p.w as i32 {
            let c = if gx % 8 == 0 { major } else { minor };
            if gx % 8 == 0 || s >= 6 {
                cv.rect(ix + gx * si, iy, 1, (p.h * s) as i32, c);
            }
        }
        for gy in 1..p.h as i32 {
            let c = if gy % 8 == 0 { major } else { minor };
            if gy % 8 == 0 || s >= 6 {
                cv.rect(ix, iy + gy * si, (p.w * s) as i32, 1, c);
            }
        }
    }

    // Rulers: numbers mark the pixel column/row they sit over.
    if o.rulers {
        let step = label_step(p.w.max(p.h), s);
        let mut x = 0;
        while x < p.w {
            let t = (x % p.period.0.max(1)).to_string();
            let cx = ix + (x * s) as i32 + si / 2 - text_w(&t) / 2;
            cv.text(cx, iy - rt - 1, &t, TEXT_DIM);
            x += step;
        }
        let mut y = 0;
        while y < p.h {
            let t = (y % p.period.1.max(1)).to_string();
            let cy = iy + (y * s) as i32 + si / 2 - TEXT_H / 2;
            cv.text(ix - 3 - text_w(&t), cy, &t, TEXT_DIM);
            y += step;
        }
    }
}

/// Tinted, semi-transparent copy of a neighbouring frame's pixel.
fn ghost_tint(p: RgbaColor, tint: (u8, u8, u8)) -> RgbaColor {
    let mix = |a: u8, b: u8| ((a as u16 + 2 * b as u16) / 3) as u8;
    RgbaColor::new(mix(p.r, tint.0), mix(p.g, tint.1), mix(p.b, tint.2), (p.a as u16 * 120 / 255) as u8)
}

/// Puts ghost frames underneath `pixels`; the frame itself wins wherever it is opaque.
fn with_ghosts(pixels: &[RgbaColor], ghosts: &[(usize, (u8, u8, u8), Vec<RgbaColor>)]) -> Vec<RgbaColor> {
    pixels
        .iter()
        .enumerate()
        .map(|(i, &px)| {
            let mut c = RgbaColor::TRANSPARENT;
            for (_, tint, g) in ghosts {
                if let Some(&gp) = g.get(i).filter(|gp| gp.a > 0) {
                    c = crate::canvas::blend_over(c, ghost_tint(gp, *tint));
                }
            }
            crate::canvas::blend_over(c, px)
        })
        .collect()
}

pub fn auto_scale(w: u32, h: u32) -> u32 {
    (512 / w.max(h)).clamp(1, 32)
}

pub fn render_preview(state: &StudioState, o: &PreviewOptions) -> Result<Preview, String> {
    let doc = &state.doc;
    if o.frames.is_empty() {
        return Err("No frames selected for preview".into());
    }
    let reference = state.reference.as_ref().filter(|r| r.visible);
    let aligned_ref = reference.map(|r| r.aligned(doc.width, doc.height));

    let mut panels = Vec::new();
    if let Some(sp) = &o.stack {
        if sp.angles.is_empty() {
            return Err("No stack angles specified".into());
        }
        for &f in &o.frames {
            for &deg in &sp.angles {
                let stack = crate::canvas::stack::render_stack(
                    doc,
                    f,
                    crate::canvas::StackOptions {
                        angle_deg: deg,
                        step: sp.step,
                        depth_shade: sp.depth_shade,
                        rotsprite: sp.rotsprite,
                    },
                )?;
                let title = if o.frames.len() > 1 || doc.frames.len() > 1 {
                    format!("F{} STACK {}d", f, deg.round() as i32 % 360)
                } else {
                    format!("STACK {}d", deg.round() as i32 % 360)
                };
                panels.push(PanelSrc {
                    title,
                    w: stack.width,
                    h: stack.height,
                    pixels: stack.pixels,
                    period: (stack.width, stack.height),
                });
            }
        }
    } else {
        for &f in &o.frames {
        let mut pixels = match o.layer {
            Some(li) => {
                let frame = doc.frames.get(f).ok_or_else(|| format!("Frame index {} out of range", f))?;
                frame.layers.get(li).ok_or_else(|| format!("Layer index {} out of range", li))?.pixels.clone()
            }
            None => doc.composite_frame(f)?,
        };
        if o.reference == ReferenceMode::Under {
            if let Some(r) = &aligned_ref {
                pixels = under(&pixels, r);
            }
        }
        let prev = f.checked_sub(1).filter(|_| matches!(o.onion, OnionMode::Prev | OnionMode::Both));
        let next = Some(f + 1)
            .filter(|&n| n < doc.frames.len() && matches!(o.onion, OnionMode::Next | OnionMode::Both));
        let mut ghosts = Vec::new();
        for (g, tint) in [(prev, ONION_PREV), (next, ONION_NEXT)] {
            if let Some(g) = g {
                let src = match o.layer {
                    Some(li) => doc.frames[g].layers.get(li).map(|l| l.pixels.clone()).unwrap_or_default(),
                    None => doc.composite_frame(g)?,
                };
                ghosts.push((g, tint, src));
            }
        }
        if !ghosts.is_empty() {
            pixels = with_ghosts(&pixels, &ghosts);
        }
        let mut title = if o.frames.len() > 1 || doc.frames.len() > 1 {
            format!("FRAME {}", f)
        } else {
            format!("CANVAS {}x{}", doc.width, doc.height)
        };
        if !ghosts.is_empty() {
            let names: Vec<String> = ghosts
                .iter()
                .map(|(g, tint, _)| format!("{}{}", if *tint == ONION_PREV { "<" } else { ">" }, g))
                .collect();
            title.push_str(&format!(" ONION {}", names.join(" ")));
        }
        if o.tiled.is_on() {
            let (nx, ny) = o.tiled.copies();
            let (cx, cy) = (1 + 2 * nx as u32, 1 + 2 * ny as u32);
            pixels = repeat_pixels(&pixels, doc.width, doc.height, cx, cy);
            title.push_str(&format!(" TILED {}x{}", cx, cy));
            panels.push(PanelSrc { title, w: doc.width * cx, h: doc.height * cy, pixels, period: (doc.width, doc.height) });
            continue;
        }
        panels.push(PanelSrc { title, w: doc.width, h: doc.height, pixels, period: (doc.width, doc.height) });
        }
    }
    if o.reference == ReferenceMode::Side {
        if let Some(r) = reference {
            // Side panel shows the reference at full strength for comparison.
            panels.push(PanelSrc {
                title: format!("REFERENCE {}x{}", r.width, r.height),
                w: r.width,
                h: r.height,
                pixels: r.pixels.clone(),
                period: (r.width, r.height),
            });
        }
    }

    let cols = o.columns.max(1) as usize;
    let max_w = panels.iter().map(|p| p.w).max().unwrap_or(1);
    let max_h = panels.iter().map(|p| p.h).max().unwrap_or(1);
    let mut s = o.scale.unwrap_or_else(|| auto_scale(max_w, max_h)).clamp(1, 64);

    // Shrink scale until the whole sheet fits.
    let layout = |s: u32| -> (i32, i32, Vec<(i32, i32)>) {
        let mut pos = Vec::new();
        let (mut x, mut y, mut row_h, mut total_w) = (PAD, PAD, 0, 0);
        for (i, p) in panels.iter().enumerate() {
            if i > 0 && i % cols == 0 {
                x = PAD;
                y += row_h + GAP;
                row_h = 0;
            }
            let (pw, ph) = panel_size(p, s, o.rulers);
            pos.push((x, y));
            x += pw + GAP;
            total_w = total_w.max(x - GAP + PAD);
            row_h = row_h.max(ph);
        }
        (total_w, y + row_h + PAD, pos)
    };
    let (mut tw, mut th, mut pos) = layout(s);
    while s > 1 && (tw as u32 > MAX_SIDE || th as u32 > MAX_SIDE) {
        s -= 1;
        (tw, th, pos) = layout(s);
    }

    let mut cv = Canvas::new(tw, th);
    for (p, &(x, y)) in panels.iter().zip(&pos) {
        draw_panel(&mut cv, x, y, p, s, o);
    }
    let rgba: Vec<u8> = cv.px.iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
    let png = encode_rgba_png(tw as u32, th as u32, &rgba)?;
    Ok(Preview { width: tw as u32, height: th as u32, scale: s, png })
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn preview_renders_scaled_pixels() {
        let mut st = StudioState::new();
        st.apply_create_canvas(4, 4, RgbaColor::TRANSPARENT, false).unwrap();
        st.doc.set_pixel(0, 0, RgbaColor::rgb(255, 0, 0));
        let o = PreviewOptions {
            frames: vec![0],
            scale: Some(10),
            grid: false,
            rulers: false,
            reference: ReferenceMode::Off,
            background: Some(RgbaColor::WHITE),
            columns: 4,
            layer: None,
            onion: OnionMode::Off,
            tiled: TiledMode::Off,
            stack: None,
        };
        let p = render_preview(&st, &o).unwrap();
        let img = image::load_from_memory(&p.png).unwrap().to_rgba8();
        // Pixel (0,0) occupies a 10x10 block right after padding + title + frame.
        let ix = PAD as u32 + 1;
        let iy = PAD as u32 + (TEXT_H + 6) as u32 + 1;
        assert_eq!(img.get_pixel(ix + 5, iy + 5).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(ix + 15, iy + 5).0, [255, 255, 255, 255]);
    }

    #[test]
    fn onion_ghosts_previous_frame_under_current() {
        let mut st = StudioState::new();
        st.apply_create_canvas(2, 1, RgbaColor::TRANSPARENT, false).unwrap();
        st.doc.set_pixel(0, 0, RgbaColor::rgb(0, 0, 0));
        st.doc.frames.push(st.doc.frames[0].clone());
        st.doc.active_frame = 1;
        st.doc.set_pixel(0, 0, RgbaColor::TRANSPARENT);
        st.doc.set_pixel(1, 0, RgbaColor::rgb(0, 255, 0));
        let o = PreviewOptions {
            frames: vec![1],
            scale: Some(10),
            grid: false,
            rulers: false,
            reference: ReferenceMode::Off,
            background: Some(RgbaColor::WHITE),
            columns: 4,
            layer: None,
            onion: OnionMode::Prev,
            tiled: TiledMode::Off,
            stack: None,
        };
        let img = image::load_from_memory(&render_preview(&st, &o).unwrap().png).unwrap().to_rgba8();
        let ix = PAD as u32 + 1;
        let iy = PAD as u32 + (TEXT_H + 6) as u32 + 1;
        // Frame 1 left pixel is empty: frame 0's black pixel shows through as a red-tinted ghost.
        let ghost = img.get_pixel(ix + 5, iy + 5).0;
        assert!(ghost[0] > ghost[2] && ghost != [255, 255, 255, 255], "expected red ghost, got {:?}", ghost);
        // Frame 1's own pixel is drawn untouched.
        assert_eq!(img.get_pixel(ix + 15, iy + 5).0, [0, 255, 0, 255]);
    }

    #[test]
    fn tiled_preview_repeats_the_canvas() {
        let mut st = StudioState::new();
        st.apply_create_canvas(2, 2, RgbaColor::TRANSPARENT, false).unwrap();
        st.doc.set_pixel(0, 0, RgbaColor::rgb(255, 0, 0));
        let o = PreviewOptions {
            frames: vec![0],
            scale: Some(10),
            grid: false,
            rulers: false,
            reference: ReferenceMode::Off,
            background: Some(RgbaColor::WHITE),
            columns: 4,
            layer: None,
            onion: OnionMode::Off,
            tiled: TiledMode::X,
            stack: None,
        };
        let p = render_preview(&st, &o).unwrap();
        let img = image::load_from_memory(&p.png).unwrap().to_rgba8();
        let ix = PAD as u32 + 1;
        let iy = PAD as u32 + (TEXT_H + 6) as u32 + 1;
        // 3 copies across, 1 down: red at x = 0, 2, 4 of the 6x2 panel.
        for cx in [0, 2, 4] {
            assert_eq!(img.get_pixel(ix + cx * 10 + 5, iy + 5).0, [255, 0, 0, 255]);
        }
        assert_eq!(img.get_pixel(ix + 15, iy + 5).0, [255, 255, 255, 255]);
        assert_eq!(img.get_pixel(ix + 5, iy + 15).0, [255, 255, 255, 255]);
    }
}
