//! 2.5D Sprite Stacking renderer: treats visible layers of a frame as
//! horizontal Z-slices (bottom layer = z=0, top layer = z=N-1), rotates each
//! slice around the canvas center, and composites them vertically.

use super::document::CanvasDocument;
use super::layer::{blend_over, with_opacity};
use super::palette::RgbaColor;

/// Maximum vertical step (slice thickness) in pixels.
pub const MAX_STACK_STEP: u32 = 8;

/// Options controlling how a frame's layers are rendered as a 2.5D sprite stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackOptions {
    /// Clockwise rotation angle in degrees (0 = as drawn).
    pub angle_deg: f32,
    /// Vertical offset (and thickness) per slice in pixels (1..=8).
    pub step: u32,
    /// Subtly darken lower slices so 2.5D volume reads cleanly.
    pub depth_shade: bool,
    /// Use Scale2x-assisted (RotSprite-style) sampling for crisper rotated edges.
    pub rotsprite: bool,
}

impl Default for StackOptions {
    fn default() -> Self {
        Self {
            angle_deg: 35.0,
            step: 1,
            depth_shade: true,
            rotsprite: false,
        }
    }
}

/// Rendered 2.5D sprite stack buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<RgbaColor>,
}

/// Fixed square footprint big enough to hold a `w x h` slice at any angle
/// without jittering as the turntable spins 360 degrees.
pub fn rotated_footprint(w: u32, h: u32) -> u32 {
    let diag = ((w as f64).hypot(h as f64)).ceil() as u32;
    diag.max(w).max(h).max(1)
}

/// Output `(width, height)` for a sprite stack of `frame_idx` with the given `step`.
pub fn stack_dimensions(doc: &CanvasDocument, frame_idx: usize, step: u32) -> Result<(u32, u32), String> {
    let frame = doc
        .frames
        .get(frame_idx)
        .ok_or_else(|| format!("Frame index {} out of range (0..{})", frame_idx, doc.frames.len()))?;
    let step = step.clamp(1, MAX_STACK_STEP);
    let visible = frame.layers.iter().filter(|l| l.visible).count() as u32;
    let foot = rotated_footprint(doc.width, doc.height);
    let extra_h = (visible.saturating_mul(step)).saturating_sub(1);
    let out_h = foot.saturating_add(extra_h).max(1);
    Ok((foot, out_h))
}

/// Evenly spaced turntable angles around 360 degrees.
pub fn turntable_angles(count: u32, start_deg: f32) -> Vec<f32> {
    let n = count.max(1);
    let delta = 360.0 / n as f32;
    (0..n).map(|i| (start_deg + i as f32 * delta).rem_euclid(360.0)).collect()
}

/// Scale2x (EPX) on a raw pixel slice for RotSprite-style sampling.
fn scale2x_slice(pixels: &[RgbaColor], w: u32, h: u32) -> Vec<RgbaColor> {
    let (wi, hi) = (w as i64, h as i64);
    let get = |x: i64, y: i64, fallback: RgbaColor| -> RgbaColor {
        if x < 0 || y < 0 || x >= wi || y >= hi {
            fallback
        } else {
            pixels[(y * wi + x) as usize]
        }
    };
    let row = (w as usize) * 2;
    let mut out = vec![RgbaColor::TRANSPARENT; row * (h as usize) * 2];
    for y in 0..hi {
        for x in 0..wi {
            let p = get(x, y, RgbaColor::TRANSPARENT);
            let a = get(x, y - 1, p);
            let b = get(x + 1, y, p);
            let c = get(x - 1, y, p);
            let d = get(x, y + 1, p);
            let (p1, p2, p3, p4) = if c != b && a != d {
                (
                    if a == c { a } else { p },
                    if a == b { b } else { p },
                    if d == c { c } else { p },
                    if d == b { d } else { p },
                )
            } else {
                (p, p, p, p)
            };
            let ox = (x as usize) * 2;
            let oy = (y as usize) * 2;
            out[oy * row + ox] = p1;
            out[oy * row + ox + 1] = p2;
            out[(oy + 1) * row + ox] = p3;
            out[(oy + 1) * row + ox + 1] = p4;
        }
    }
    out
}

#[inline]
fn shade_color(c: RgbaColor, factor: f32) -> RgbaColor {
    if factor >= 0.999 || c.a == 0 {
        return c;
    }
    RgbaColor {
        r: ((c.r as f32) * factor).round().clamp(0.0, 255.0) as u8,
        g: ((c.g as f32) * factor).round().clamp(0.0, 255.0) as u8,
        b: ((c.b as f32) * factor).round().clamp(0.0, 255.0) as u8,
        a: c.a,
    }
}

/// Render `frame_idx` as a 2.5D sprite stack (bottom visible layer at the base,
/// top visible layer highest).
pub fn render_stack(
    doc: &CanvasDocument,
    frame_idx: usize,
    opts: StackOptions,
) -> Result<StackImage, String> {
    let frame = doc
        .frames
        .get(frame_idx)
        .ok_or_else(|| format!("Frame index {} out of range (0..{})", frame_idx, doc.frames.len()))?;

    let step = opts.step.clamp(1, MAX_STACK_STEP);
    let visible_layers: Vec<_> = frame.layers.iter().filter(|l| l.visible).collect();
    let foot = rotated_footprint(doc.width, doc.height);
    let extra_h = (visible_layers.len() as u32)
        .saturating_mul(step)
        .saturating_sub(1);
    let out_w = foot;
    let out_h = foot.saturating_add(extra_h).max(1);

    let mut out = vec![RgbaColor::TRANSPARENT; (out_w as usize) * (out_h as usize)];
    if visible_layers.is_empty() {
        return Ok(StackImage { width: out_w, height: out_h, pixels: out });
    }

    let rad = opts.angle_deg.rem_euclid(360.0).to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let sw = doc.width as i32;
    let sh = doc.height as i32;
    let cx_src = doc.width as f32 * 0.5;
    let cy_src = doc.height as f32 * 0.5;
    let cx_dst = foot as f32 * 0.5;
    let cy_dst = foot as f32 * 0.5;

    // Precompute source coordinates for every pixel in the `foot x foot` footprint
    // so we don't repeat trig/mul across every layer.
    let sample_scale: f32 = if opts.rotsprite { 2.0 } else { 1.0 };
    let sample_w = if opts.rotsprite { sw * 2 } else { sw };
    let sample_h = if opts.rotsprite { sh * 2 } else { sh };

    let foot_us = foot as usize;
    let mut coords: Vec<i32> = Vec::with_capacity(foot_us * foot_us);
    for dy in 0..foot as i32 {
        let ry = dy as f32 + 0.5 - cy_dst;
        for dx in 0..foot as i32 {
            let rx = dx as f32 + 0.5 - cx_dst;
            // Clockwise rotation: inverse maps dst -> src.
            let sx = ((rx * cos_a + ry * sin_a + cx_src) * sample_scale).floor() as i32;
            let sy = ((-rx * sin_a + ry * cos_a + cy_src) * sample_scale).floor() as i32;
            if sx >= 0 && sy >= 0 && sx < sample_w && sy < sample_h {
                coords.push(sy * sample_w + sx);
            } else {
                coords.push(-1);
            }
        }
    }

    let total_slices = visible_layers.len();
    let out_w_us = out_w as usize;

    for (k, layer) in visible_layers.iter().enumerate() {
        if layer.opacity == 0 {
            continue;
        }
        let shade_factor = if opts.depth_shade && total_slices > 1 {
            let t = k as f32 / (total_slices - 1) as f32;
            0.70 + 0.30 * t
        } else {
            1.0
        };

        let scaled_buf;
        let src_pixels: &[RgbaColor] = if opts.rotsprite {
            scaled_buf = scale2x_slice(&layer.pixels, doc.width, doc.height);
            &scaled_buf
        } else {
            &layer.pixels
        };

        for sub in 0..step {
            let lift = (k as u32) * step + sub;
            let y_origin = extra_h.saturating_sub(lift) as usize;
            for dy in 0..foot_us {
                let dst_row = (y_origin + dy) * out_w_us;
                let coord_row = dy * foot_us;
                for dx in 0..foot_us {
                    let src_idx = coords[coord_row + dx];
                    if src_idx < 0 {
                        continue;
                    }
                    let mut c = src_pixels[src_idx as usize];
                    if c.a == 0 {
                        continue;
                    }
                    c = with_opacity(c, layer.opacity);
                    if c.a == 0 {
                        continue;
                    }
                    c = shade_color(c, shade_factor);
                    let dst_idx = dst_row + dx;
                    out[dst_idx] = blend_over(out[dst_idx], c);
                }
            }
        }
    }

    Ok(StackImage { width: out_w, height: out_h, pixels: out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::CanvasDocument;

    #[test]
    fn stack_lifts_upper_layers_and_respects_visibility() {
        let mut doc = CanvasDocument::new_canvas(4, 4, RgbaColor::TRANSPARENT).unwrap();
        doc.set_pixel(2, 2, RgbaColor::rgb(200, 0, 0));
        doc.manage_layer("create", "Top").unwrap();
        doc.set_pixel(2, 2, RgbaColor::rgb(0, 200, 0));

        let img = render_stack(
            &doc,
            0,
            StackOptions { angle_deg: 0.0, step: 2, depth_shade: false, rotsprite: false },
        )
        .unwrap();

        let foot = rotated_footprint(4, 4);
        assert_eq!(img.width, foot);
        assert_eq!(img.height, foot + 3); // 2 layers * step 2 - 1 = 3 extra rows

        // Both red (bottom slice) and green (top slice) should be visible in the stack.
        let red_count = img.pixels.iter().filter(|&&c| c == RgbaColor::rgb(200, 0, 0)).count();
        let green_count = img.pixels.iter().filter(|&&c| c == RgbaColor::rgb(0, 200, 0)).count();
        assert!(red_count > 0, "bottom slice should be visible");
        assert!(green_count > 0, "top slice should be visible");

        // Hiding top layer removes green pixels.
        doc.frames[0].layers[1].visible = false;
        let img2 = render_stack(
            &doc,
            0,
            StackOptions { angle_deg: 0.0, step: 2, depth_shade: false, rotsprite: false },
        )
        .unwrap();
        assert_eq!(img2.pixels.iter().filter(|&&c| c == RgbaColor::rgb(0, 200, 0)).count(), 0);
    }

    #[test]
    fn stack_depth_shade_darkens_bottom_slice() {
        let mut doc = CanvasDocument::new_canvas(4, 4, RgbaColor::TRANSPARENT).unwrap();
        doc.set_pixel(2, 2, RgbaColor::rgb(200, 200, 200));
        doc.manage_layer("create", "Top").unwrap();
        doc.set_pixel(2, 2, RgbaColor::rgb(200, 200, 200));

        let img = render_stack(
            &doc,
            0,
            StackOptions { angle_deg: 0.0, step: 1, depth_shade: true, rotsprite: false },
        )
        .unwrap();

        // Top slice keeps full 200, bottom slice is shaded to ~140 (0.7 * 200).
        assert!(img.pixels.contains(&RgbaColor::rgb(200, 200, 200)));
        assert!(img.pixels.contains(&RgbaColor::rgb(140, 140, 140)));
    }

    #[test]
    fn stack_rotsprite_and_turntable_angles() {
        let mut doc = CanvasDocument::new_canvas(8, 8, RgbaColor::TRANSPARENT).unwrap();
        for y in 2..6 {
            for x in 2..6 {
                doc.set_pixel(x, y, RgbaColor::rgb(80, 160, 240));
            }
        }
        let angles = turntable_angles(8, 0.0);
        assert_eq!(angles.len(), 8);
        assert_eq!(angles[0], 0.0);
        assert_eq!(angles[2], 90.0);

        let img = render_stack(
            &doc,
            0,
            StackOptions { angle_deg: 45.0, step: 1, depth_shade: false, rotsprite: true },
        )
        .unwrap();
        assert!(img.pixels.iter().any(|c| c.a > 0));
    }
}
