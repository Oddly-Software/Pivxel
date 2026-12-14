use std::collections::HashMap;

use super::document::CanvasDocument;
use super::palette::RgbaColor;
use super::tools::bresenham_line;

fn put(doc: &mut CanvasDocument, x: i32, y: i32, c: RgbaColor) -> u32 {
    let c = doc.constrain(c);
    match doc.get_pixel(x, y) {
        Some(old) if old != c => doc.set_pixel(x, y, c) as u32,
        _ => 0,
    }
}

pub fn line(doc: &mut CanvasDocument, x0: i32, y0: i32, x1: i32, y1: i32, c: RgbaColor) -> u32 {
    bresenham_line(x0, y0, x1, y1)
        .into_iter()
        .map(|(x, y)| put(doc, x, y, c))
        .sum()
}

/// Connected polyline through `points`; `closed` joins last back to first.
pub fn polyline(doc: &mut CanvasDocument, points: &[(i32, i32)], closed: bool, c: RgbaColor) -> u32 {
    let mut n = 0;
    for w in points.windows(2) {
        n += line(doc, w[0].0, w[0].1, w[1].0, w[1].1, c);
    }
    if closed && points.len() > 2 {
        let (a, b) = (points[points.len() - 1], points[0]);
        n += line(doc, a.0, a.1, b.0, b.1, c);
    }
    if points.len() == 1 {
        n += put(doc, points[0].0, points[0].1, c);
    }
    n
}

pub fn rect_outline(doc: &mut CanvasDocument, x: i32, y: i32, w: i32, h: i32, c: RgbaColor) -> u32 {
    if w <= 0 || h <= 0 {
        return 0;
    }
    let (x1, y1) = (x + w - 1, y + h - 1);
    let mut n = 0;
    for px in x..=x1 {
        n += put(doc, px, y, c);
        n += put(doc, px, y1, c);
    }
    for py in y..=y1 {
        n += put(doc, x, py, c);
        n += put(doc, x1, py, c);
    }
    n
}

/// Ellipse inscribed in the box [x, x+w) x [y, y+h). Produces clean
/// single-pixel outlines (no doubled corners) and exact fills.
pub fn ellipse(doc: &mut CanvasDocument, x: i32, y: i32, w: i32, h: i32, filled: bool, c: RgbaColor) -> u32 {
    if w <= 0 || h <= 0 {
        return 0;
    }
    let inside = |px: i32, py: i32| -> bool {
        let rx = w as f64 / 2.0;
        let ry = h as f64 / 2.0;
        let dx = (px as f64 + 0.5 - (x as f64 + rx)) / rx;
        let dy = (py as f64 + 0.5 - (y as f64 + ry)) / ry;
        dx * dx + dy * dy <= 1.0
    };
    let mut n = 0;
    for py in y..y + h {
        for px in x..x + w {
            if !inside(px, py) {
                continue;
            }
            // Outline = inside pixels with a 4-neighbour outside the shape.
            let edge = !inside(px - 1, py) || !inside(px + 1, py) || !inside(px, py - 1) || !inside(px, py + 1);
            if filled || edge {
                n += put(doc, px, py, c);
            }
        }
    }
    n
}

/// Paint from rows of characters. `legend` maps a char to a color; chars not
/// in the legend (and ' ' / '.') are skipped so existing pixels show through.
pub fn draw_map(
    doc: &mut CanvasDocument,
    x: i32,
    y: i32,
    rows: &[String],
    legend: &HashMap<char, RgbaColor>,
) -> (u32, Vec<char>) {
    let mut n = 0;
    let mut unknown = Vec::new();
    for (ry, row) in rows.iter().enumerate() {
        for (rx, ch) in row.chars().enumerate() {
            match legend.get(&ch) {
                Some(&c) => n += put(doc, x + rx as i32, y + ry as i32, c),
                None => {
                    if ch != '.' && ch != ' ' && !unknown.contains(&ch) {
                        unknown.push(ch);
                    }
                }
            }
        }
    }
    (n, unknown)
}

pub fn mirror(doc: &mut CanvasDocument, axis: &str, reverse: bool, center: Option<i32>) -> Result<u32, String> {
    let w = doc.width as i32;
    let h = doc.height as i32;
    let horizontal = match axis {
        "x" | "horizontal" | "left_right" => true,
        "y" | "vertical" | "top_bottom" => false,
        other => return Err(format!("Unknown mirror axis '{}', use 'x' or 'y'", other)),
    };
    // Mirror line: pixel p maps to (2*c - 1 - p), c = split position.
    let span = if horizontal { w } else { h };
    let c = center.unwrap_or((span + 1) / 2).clamp(0, span);
    let odd_center = center.is_none() && span % 2 == 1;
    let mut n = 0;
    let src_pixels = doc.active_layer_ref().pixels.clone();
    let get = |x: i32, y: i32| src_pixels[(y * w + x) as usize];
    for y in 0..h {
        for x in 0..w {
            let p = if horizontal { x } else { y };
            // For an odd canvas with default center the middle row/col maps to itself.
            let mirror_p = if odd_center { span - 1 - p } else { 2 * c - 1 - p };
            let is_dest = if reverse { p < mirror_p } else { p > mirror_p };
            if !is_dest || mirror_p < 0 || mirror_p >= span {
                continue;
            }
            let (sx, sy) = if horizontal { (mirror_p, y) } else { (x, mirror_p) };
            n += put(doc, x, y, get(sx, sy));
        }
    }
    Ok(n)
}

pub fn flip(doc: &mut CanvasDocument, axis: &str) -> Result<u32, String> {
    let w = doc.width as i32;
    let h = doc.height as i32;
    let src = doc.active_layer_ref().pixels.clone();
    let horizontal = match axis {
        "x" | "horizontal" => true,
        "y" | "vertical" => false,
        other => return Err(format!("Unknown flip axis '{}', use 'x' or 'y'", other)),
    };
    let mut n = 0;
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = if horizontal { (w - 1 - x, y) } else { (x, h - 1 - y) };
            n += put(doc, x, y, src[(sy * w + sx) as usize]);
        }
    }
    Ok(n)
}

/// Move layer contents by (dx, dy). `wrap` wraps around edges; otherwise
/// vacated pixels become transparent.
pub fn shift(doc: &mut CanvasDocument, dx: i32, dy: i32, wrap: bool) -> u32 {
    let w = doc.width as i32;
    let h = doc.height as i32;
    let src = doc.active_layer_ref().pixels.clone();
    let mut n = 0;
    for y in 0..h {
        for x in 0..w {
            let (mut sx, mut sy) = (x - dx, y - dy);
            if wrap {
                sx = sx.rem_euclid(w);
                sy = sy.rem_euclid(h);
            }
            let c = if sx >= 0 && sy >= 0 && sx < w && sy < h {
                src[(sy * w + sx) as usize]
            } else {
                RgbaColor::TRANSPARENT
            };
            n += put(doc, x, y, c);
        }
    }
    n
}

/// Add a 1px outline around every opaque shape on the active layer.
/// `outside` draws on transparent pixels touching the shape; otherwise the
/// shape's own edge pixels are recolored. `diagonal` uses 8-neighbourhood.
pub fn outline(doc: &mut CanvasDocument, c: RgbaColor, outside: bool, diagonal: bool) -> u32 {
    let w = doc.width as i32;
    let h = doc.height as i32;
    let src = doc.active_layer_ref().pixels.clone();
    let solid = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && src[(y * w + x) as usize].a > 0;
    let ortho = [(-1, 0), (1, 0), (0, -1), (0, 1)];
    let diag = [(-1, -1), (1, -1), (-1, 1), (1, 1)];
    let mut n = 0;
    for y in 0..h {
        for x in 0..w {
            let me = solid(x, y);
            if me == outside {
                continue;
            }
            let mut hit = ortho.iter().any(|(ox, oy)| solid(x + ox, y + oy) != me);
            if !hit && diagonal {
                hit = diag.iter().any(|(ox, oy)| solid(x + ox, y + oy) != me);
            }
            if hit {
                n += put(doc, x, y, c);
            }
        }
    }
    n
}

/// Recolor every pixel exactly matching `from`. `all_frames` applies to the
/// same layer in every frame.
pub fn replace_color(doc: &mut CanvasDocument, from: RgbaColor, to: RgbaColor, all_frames: bool) -> u32 {
    replace_color_scoped(doc, from, to, 0, false, all_frames)
}

/// Does `p` count as `from` within `tolerance` (largest per-channel RGBA
/// difference)? Fully transparent pixels all match each other.
pub fn color_matches(p: RgbaColor, from: RgbaColor, tolerance: u8) -> bool {
    if p.a == 0 && from.a == 0 {
        return true;
    }
    let d = |a: u8, b: u8| a.abs_diff(b);
    d(p.r, from.r).max(d(p.g, from.g)).max(d(p.b, from.b)).max(d(p.a, from.a)) <= tolerance
}

/// Recolor pixels matching `from` (within `tolerance`) to `to`, on the active
/// layer or every layer, in the active frame or every frame. Tilemap layers
/// are skipped (their pixels come from tiles), and so are locked layers when
/// `all_layers` is set. Returns how many pixels changed.
pub fn replace_color_scoped(
    doc: &mut CanvasDocument,
    from: RgbaColor,
    to: RgbaColor,
    tolerance: u8,
    all_layers: bool,
    all_frames: bool,
) -> u32 {
    let to = doc.constrain(to);
    let frames: Vec<usize> = if all_frames {
        (0..doc.frames.len()).collect()
    } else {
        vec![doc.active_frame]
    };
    let layers: Vec<usize> = if all_layers {
        (0..doc.frames[0].layers.len()).filter(|&l| !doc.frames[0].layers[l].locked).collect()
    } else {
        vec![doc.active_layer]
    };
    let mut n = 0;
    for f in frames {
        for &l in &layers {
            let layer = &mut doc.frames[f].layers[l];
            if layer.tiles.is_some() {
                continue;
            }
            for p in layer.pixels.iter_mut() {
                if *p != to && color_matches(*p, from, tolerance) {
                    *p = to;
                    n += 1;
                }
            }
        }
    }
    n
}

fn rgb_to_hsl(c: RgbaColor) -> (f64, f64, f64) {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64, a: u8) -> RgbaColor {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to8 = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    RgbaColor::new(to8(r), to8(g), to8(b), a)
}

/// Pixel-art style ramp around `base`: darker steps shift hue toward
/// blue/purple and gain saturation, lighter steps shift toward yellow and
/// desaturate. Returns `steps` colors ordered dark -> light with `base` in
/// the middle (or as close as possible).
pub fn color_ramp(base: RgbaColor, steps: u32, hue_shift: f64, contrast: f64) -> Vec<RgbaColor> {
    let steps = steps.clamp(2, 16) as i32;
    let (h, s, l) = rgb_to_hsl(base);
    let mid = (steps - 1) / 2;
    (0..steps)
        .map(|i| {
            if i == mid {
                return base;
            }
            let t = (i - mid) as f64 / (steps - 1).max(1) as f64; // -0.5..0.5
            // Shadows rotate toward 240 (blue), highlights toward 60 (yellow).
            let target = if t < 0.0 { 240.0 } else { 60.0 };
            let mut dh = (target - h).rem_euclid(360.0);
            if dh > 180.0 {
                dh -= 360.0;
            }
            let nh = h + dh.signum() * (hue_shift * t.abs() * 2.0).min(dh.abs());
            let nl = (l + t * contrast).clamp(0.03, 0.97);
            let ns = if t < 0.0 {
                (s + t.abs() * 0.15).min(1.0)
            } else {
                (s - t * 0.25).max(0.0)
            };
            hsl_to_rgb(nh, ns, nl, base.a)
        })
        .collect()
}

fn luminance(c: RgbaColor) -> f64 {
    0.299 * c.r as f64 + 0.587 * c.g as f64 + 0.114 * c.b as f64
}

fn rgb_dist(a: RgbaColor, b: RgbaColor) -> f64 {
    let (dr, dg, db) = (a.r as f64 - b.r as f64, a.g as f64 - b.g as f64, a.b as f64 - b.b as f64);
    (dr * dr + dg * dg + db * db).sqrt()
}

/// One step darker (or lighter) than `c` for pixel-art shading. The step is a
/// hue-shifted ramp color, but if the palette already has a color close to it
/// on the right side of `c`, that palette color is used instead, so repeated
/// shading settles on the sprite's own ramp instead of inventing new colors.
pub fn shade_step(c: RgbaColor, palette: &[RgbaColor], darker: bool) -> RgbaColor {
    let ramp = color_ramp(c, 5, 18.0, 0.45);
    let target = if darker { ramp[1] } else { ramp[3] };
    let lc = luminance(c);
    palette
        .iter()
        .filter(|p| p.a > 0 && **p != c)
        .filter(|p| if darker { luminance(**p) < lc - 4.0 } else { luminance(**p) > lc + 4.0 })
        .map(|p| (*p, rgb_dist(*p, target)))
        .filter(|(_, d)| *d < 34.0)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(p, _)| p)
        .unwrap_or(RgbaColor { a: c.a, ..target })
}

/// Direction *toward* the light, e.g. "top-left" -> (-1, -1).
pub fn parse_light(s: &str) -> Result<(i32, i32), String> {
    Ok(match s.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
        "top-left" | "tl" | "nw" => (-1, -1),
        "top" | "t" | "n" | "up" => (0, -1),
        "top-right" | "tr" | "ne" => (1, -1),
        "left" | "l" | "w" => (-1, 0),
        "right" | "r" | "e" => (1, 0),
        "bottom-left" | "bl" | "sw" => (-1, 1),
        "bottom" | "b" | "s" | "down" => (0, 1),
        "bottom-right" | "br" | "se" => (1, 1),
        other => return Err(format!("Unknown light direction '{}': use top-left, top, top-right, left, right, bottom-left, bottom or bottom-right", other)),
    })
}

#[derive(Clone, Debug)]
pub struct ShadeOptions {
    /// Direction toward the light, from `parse_light`.
    pub light: (i32, i32),
    /// How many pixels in from the shadow-side edge get shaded.
    pub width: u32,
    /// Also add a 1px highlight on the edges facing the light.
    pub highlight: bool,
    /// Shade only this color (otherwise every color except `skip`).
    pub only: Option<RgbaColor>,
    /// Colors never shaded (e.g. outlines). Very dark colors are skipped
    /// automatically unless `only` names them.
    pub skip: Vec<RgbaColor>,
}

#[derive(Clone, Debug, Default)]
pub struct ShadeReport {
    pub changed: u32,
    /// (base, shadow, highlight) for every color that was shaded.
    pub colors: Vec<(RgbaColor, RgbaColor, Option<RgbaColor>)>,
}

/// Shade every flat color area on the active layer as if lit from
/// `opts.light`: pixels within `width` of an area's edge on the far side from
/// the light get a darker step, and optionally the lit edge gets a lighter one.
/// Areas are same-color regions, so outlines, other colors and transparency
/// all count as edges. Uses palette colors when close ones exist.
pub fn shade(doc: &mut CanvasDocument, opts: &ShadeOptions) -> ShadeReport {
    let w = doc.width as i32;
    let h = doc.height as i32;
    let src = doc.active_layer_ref().pixels.clone();
    let palette = doc.palette.colors.clone();
    let at = |x: i32, y: i32| -> Option<RgbaColor> {
        (x >= 0 && y >= 0 && x < w && y < h).then(|| src[(y * w + x) as usize])
    };
    let wants = |c: RgbaColor| -> bool {
        if c.a == 0 {
            return false;
        }
        match opts.only {
            Some(o) => c == o,
            None => !opts.skip.contains(&c) && luminance(c) >= 40.0,
        }
    };
    let (lx, ly) = opts.light;
    let (sx, sy) = (-lx, -ly);
    let width = opts.width.clamp(1, 8) as i32;
    let mut steps: HashMap<RgbaColor, (RgbaColor, Option<RgbaColor>)> = HashMap::new();
    let mut report = ShadeReport::default();

    for y in 0..h {
        for x in 0..w {
            let c = src[(y * w + x) as usize];
            if !wants(c) {
                continue;
            }
            let same = |px: i32, py: i32| at(px, py) == Some(c);
            let in_shadow = (1..=width).any(|k| {
                (sx != 0 && !same(x + k * sx, y)) || (sy != 0 && !same(x, y + k * sy))
            });
            let lit_edge = opts.highlight
                && !in_shadow
                && ((lx != 0 && !same(x + lx, y)) || (ly != 0 && !same(x, y + ly)));
            if !in_shadow && !lit_edge {
                continue;
            }
            let (dark, light) = *steps.entry(c).or_insert_with(|| {
                let light = opts.highlight.then(|| shade_step(c, &palette, false));
                (shade_step(c, &palette, true), light)
            });
            let target = if in_shadow { dark } else { light.unwrap_or(c) };
            report.changed += put(doc, x, y, target);
        }
    }
    let mut colors: Vec<_> = steps.into_iter().map(|(b, (d, l))| (b, d, l)).collect();
    colors.sort_by_key(|(b, _, _)| b.to_hex());
    report.colors = colors;
    report
}

const BAYER4: [[f32; 4]; 4] = [
    [0.0 / 16.0, 8.0 / 16.0, 2.0 / 16.0, 10.0 / 16.0],
    [12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0, 6.0 / 16.0],
    [3.0 / 16.0, 11.0 / 16.0, 1.0 / 16.0, 9.0 / 16.0],
    [15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
];

fn nearest_palette_color(r: f32, g: f32, b: f32, palette: &[RgbaColor]) -> RgbaColor {
    let mut best = palette[0];
    let mut best_dist = f32::MAX;
    for &p in palette {
        let dr = r - p.r as f32;
        let dg = g - p.g as f32;
        let db = b - p.b as f32;
        // Perceptually weighted RGB distance (green > red > blue).
        let dist = 2.0 * dr * dr + 4.0 * dg * dg + 3.0 * db * db;
        if dist < best_dist {
            best_dist = dist;
            best = p;
        }
    }
    best
}

/// Remap non-transparent pixels to the closest color in `doc.palette.colors`,
/// with optional 4x4 ordered Bayer dithering. Skips locked and tilemap layers.
pub fn remap_to_palette(
    doc: &mut CanvasDocument,
    dither: bool,
    all_layers: bool,
    all_frames: bool,
) -> Result<u32, String> {
    let opaque_pal: Vec<RgbaColor> = doc
        .palette
        .colors
        .iter()
        .copied()
        .filter(|c| c.a > 0)
        .collect();
    if opaque_pal.is_empty() {
        return Err("Palette has no opaque colors".to_string());
    }

    let w = doc.width as usize;
    let h = doc.height as usize;
    let frames: Vec<usize> = if all_frames {
        (0..doc.frames.len()).collect()
    } else {
        vec![doc.active_frame]
    };
    let layer_count = doc.frames[0].layers.len();
    let layers: Vec<usize> = if all_layers {
        (0..layer_count).collect()
    } else {
        vec![doc.active_layer]
    };

    let mut changed = 0u32;
    let spread = 32.0f32;
    for fi in frames {
        for &li in &layers {
            let layer = &mut doc.frames[fi].layers[li];
            if layer.locked || layer.tiles.is_some() {
                continue;
            }
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let c = layer.pixels[row + x];
                    if c.a == 0 {
                        continue;
                    }
                    let bias = if dither {
                        (BAYER4[y & 3][x & 3] - 0.5) * spread
                    } else {
                        0.0
                    };
                    let r = (c.r as f32 + bias).clamp(0.0, 255.0);
                    let g = (c.g as f32 + bias).clamp(0.0, 255.0);
                    let b = (c.b as f32 + bias).clamp(0.0, 255.0);
                    let mapped = nearest_palette_color(r, g, b, &opaque_pal);
                    let next = RgbaColor::new(mapped.r, mapped.g, mapped.b, c.a);
                    if next != c {
                        layer.pixels[row + x] = next;
                        changed += 1;
                    }
                }
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(w: u32, h: u32) -> CanvasDocument {
        CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT).unwrap()
    }

    #[test]
    fn ellipse_outline_is_single_pixel_and_symmetric() {
        let mut d = doc(9, 9);
        let k = RgbaColor::BLACK;
        assert!(ellipse(&mut d, 0, 0, 9, 9, false, k) > 0);
        for y in 0..9 {
            for x in 0..9 {
                assert_eq!(d.get_pixel(x, y), d.get_pixel(8 - x, y));
                assert_eq!(d.get_pixel(x, y), d.get_pixel(x, 8 - y));
            }
        }
        assert_eq!(d.get_pixel(4, 4), Some(RgbaColor::TRANSPARENT));
    }

    #[test]
    fn mirror_copies_left_to_right() {
        let mut d = doc(4, 1);
        let r = RgbaColor::rgb(255, 0, 0);
        d.set_pixel(0, 0, r);
        mirror(&mut d, "x", false, None).unwrap();
        assert_eq!(d.get_pixel(3, 0), Some(r));
        let mut d = doc(5, 1);
        d.set_pixel(1, 0, r);
        mirror(&mut d, "x", false, None).unwrap();
        assert_eq!(d.get_pixel(3, 0), Some(r));
    }

    #[test]
    fn outline_and_replace() {
        let mut d = doc(5, 5);
        let r = RgbaColor::rgb(255, 0, 0);
        d.set_pixel(2, 2, r);
        assert_eq!(outline(&mut d, RgbaColor::BLACK, true, false), 4);
        assert_eq!(replace_color(&mut d, RgbaColor::BLACK, r, false), 4);
    }

    #[test]
    fn replace_with_tolerance_and_scope() {
        let mut d = doc(2, 1);
        let (a, near, b) = (RgbaColor::rgb(100, 100, 100), RgbaColor::rgb(104, 98, 100), RgbaColor::rgb(0, 200, 0));
        d.set_pixel(0, 0, a);
        d.set_pixel(1, 0, near);
        d.manage_layer("create", "Top").unwrap();
        d.set_pixel(0, 0, a);
        d.manage_layer("create", "Locked").unwrap();
        d.set_pixel(0, 0, a);
        d.manage_layer("lock", "Locked").unwrap();
        d.duplicate_frame();
        // Exact, active layer and frame only.
        assert_eq!(replace_color_scoped(&mut d, a, b, 0, false, false), 1);
        // Tolerance 4 reaches the near color; locked layers are left alone.
        assert_eq!(replace_color_scoped(&mut d, a, b, 4, true, true), 6);
        assert_eq!(d.frames[0].layers[0].pixels, vec![b, b]);
        assert_eq!(d.frames[0].layers[2].pixels[0], a);
    }

    #[test]
    fn draw_map_reports_unknown_chars() {
        let mut d = doc(3, 2);
        let mut legend = HashMap::new();
        legend.insert('k', RgbaColor::BLACK);
        let (n, unknown) = draw_map(&mut d, 0, 0, &["k.k".into(), "kzk".into()], &legend);
        assert_eq!(n, 4);
        assert_eq!(unknown, vec!['z']);
    }

    #[test]
    fn ramp_keeps_base_and_orders_dark_to_light() {
        let base = RgbaColor::rgb(200, 60, 60);
        let ramp = color_ramp(base, 5, 20.0, 0.6);
        assert_eq!(ramp[2], base);
        let lum = |c: &RgbaColor| c.r as u32 + c.g as u32 + c.b as u32;
        assert!(ramp.windows(2).all(|w| lum(&w[0]) <= lum(&w[1])));
    }
}
