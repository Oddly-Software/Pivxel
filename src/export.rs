use std::path::Path;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::canvas::{CanvasDocument, RgbaColor};

pub const EXPORT_SCALE_PRESETS: [u32; 4] = [1, 2, 4, 8];
pub const MAX_EXPORT_PIXELS: usize = 134_217_728;

pub fn scale_nearest(
    pixels: &[RgbaColor],
    width: u32,
    height: u32,
    scale: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if scale == 0 {
        return Err("Scale factor must be >= 1".to_string());
    }
    if width == 0 || height == 0 {
        return Err("Dimensions must be >= 1".to_string());
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Image dimensions overflow".to_string())?;
    if pixels.len() != expected_len {
        return Err(format!(
            "Pixel buffer length {} does not match {}x{}",
            pixels.len(),
            width,
            height
        ));
    }

    let out_w = width
        .checked_mul(scale)
        .ok_or_else(|| "Scaled width overflow".to_string())?;
    let out_h = height
        .checked_mul(scale)
        .ok_or_else(|| "Scaled height overflow".to_string())?;
    let out_pixels = (out_w as usize)
        .checked_mul(out_h as usize)
        .ok_or_else(|| "Scaled buffer size overflow".to_string())?;
    if out_pixels > MAX_EXPORT_PIXELS {
        return Err("Export dimensions exceed maximum export pixel limit".to_string());
    }
    let out_bytes = out_pixels
        .checked_mul(4)
        .ok_or_else(|| "Scaled buffer size overflow".to_string())?;

    let mut out = Vec::with_capacity(out_bytes);
    let sw = width as usize;
    let s = scale as usize;

    for sy in 0..height as usize {
        let row_start = sy * sw;
        for _ in 0..s {
            for sx in 0..sw {
                let p = pixels[row_start + sx];
                for _ in 0..s {
                    out.push(p.r);
                    out.push(p.g);
                    out.push(p.b);
                    out.push(p.a);
                }
            }
        }
    }

    Ok((out_w, out_h, out))
}

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Image dimensions overflow".to_string())?;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA byte length {} does not match {}x{}x4",
            rgba.len(),
            width,
            height
        ));
    }

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encoding failed: {}", e))?;
    Ok(png_bytes)
}

pub fn export_frame_png_bytes(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
) -> Result<Vec<u8>, String> {
    let composited = doc.composite_frame(frame_idx)?;
    let (out_w, out_h, rgba) = scale_nearest(&composited, doc.width, doc.height, scale)?;
    encode_rgba_png(out_w, out_h, &rgba)
}

pub fn export_frame_png_file(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
    path: &Path,
) -> Result<(), String> {
    let bytes = export_frame_png_bytes(doc, frame_idx, scale)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write PNG file: {}", e))
}

pub fn render_sprite_sheet(
    doc: &CanvasDocument,
    scale: u32,
    columns: Option<u32>,
) -> Result<(u32, u32, Vec<u8>), String> {
    let all: Vec<usize> = (0..doc.frames.len()).collect();
    render_sprite_sheet_frames(doc, &all, scale, columns)
}

/// Sprite sheet of the given frames, in order, laid out left to right then down.
pub fn render_sprite_sheet_frames(
    doc: &CanvasDocument,
    frame_list: &[usize],
    scale: u32,
    columns: Option<u32>,
) -> Result<(u32, u32, Vec<u8>), String> {
    if scale == 0 {
        return Err("Scale factor must be >= 1".to_string());
    }
    if columns == Some(0) {
        return Err("Sprite sheet columns must be >= 1".to_string());
    }
    if frame_list.is_empty() {
        return Err("No frames to export".to_string());
    }
    if let Some(&bad) = frame_list.iter().find(|&&f| f >= doc.frames.len()) {
        return Err(format!("Frame index {} out of range (0..{})", bad, doc.frames.len()));
    }

    let frame_count = u32::try_from(frame_list.len())
        .map_err(|_| "Frame count overflow".to_string())?;
    let cols = columns.unwrap_or(frame_count);
    let rows = frame_count.div_ceil(cols);

    let fw_scaled = doc
        .width
        .checked_mul(scale)
        .ok_or_else(|| "Scaled frame width overflow".to_string())?;
    let fh_scaled = doc
        .height
        .checked_mul(scale)
        .ok_or_else(|| "Scaled frame height overflow".to_string())?;
    let sheet_w = cols
        .checked_mul(fw_scaled)
        .ok_or_else(|| "Sprite sheet width overflow".to_string())?;
    let sheet_h = rows
        .checked_mul(fh_scaled)
        .ok_or_else(|| "Sprite sheet height overflow".to_string())?;

    let total_pixels = (sheet_w as usize)
        .checked_mul(sheet_h as usize)
        .ok_or_else(|| "Sprite sheet buffer size overflow".to_string())?;
    if total_pixels > MAX_EXPORT_PIXELS {
        return Err("Sprite sheet dimensions exceed maximum export pixel limit".to_string());
    }
    let total_bytes = total_pixels
        .checked_mul(4)
        .ok_or_else(|| "Sprite sheet buffer size overflow".to_string())?;
    let mut sheet = vec![0u8; total_bytes];

    let cell_row_bytes = (fw_scaled as usize) * 4;
    let sheet_row_bytes = (sheet_w as usize) * 4;

    for (idx, &frame) in frame_list.iter().enumerate() {
        let composited = doc.composite_frame(frame)?;
        let (_, _, frame_rgba) = scale_nearest(&composited, doc.width, doc.height, scale)?;

        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let dst_x_bytes = (col as usize) * cell_row_bytes;
        let dst_y_start = (row as usize) * (fh_scaled as usize);

        for fy in 0..fh_scaled as usize {
            let src_off = fy * cell_row_bytes;
            let dst_off = (dst_y_start + fy) * sheet_row_bytes + dst_x_bytes;
            sheet[dst_off..dst_off + cell_row_bytes]
                .copy_from_slice(&frame_rgba[src_off..src_off + cell_row_bytes]);
        }
    }

    Ok((sheet_w, sheet_h, sheet))
}

pub fn export_sprite_sheet_png_bytes(
    doc: &CanvasDocument,
    scale: u32,
    columns: Option<u32>,
) -> Result<Vec<u8>, String> {
    let (sheet_w, sheet_h, rgba) = render_sprite_sheet(doc, scale, columns)?;
    encode_rgba_png(sheet_w, sheet_h, &rgba)
}

pub fn export_sprite_sheet_png_file(
    doc: &CanvasDocument,
    scale: u32,
    columns: Option<u32>,
    path: &Path,
) -> Result<(), String> {
    let bytes = export_sprite_sheet_png_bytes(doc, scale, columns)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write sprite sheet PNG: {}", e))
}


/// Result details for a GIF export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifInfo {
    pub width: u32,
    pub height: u32,
    pub frames: usize,
    pub colors: usize,
    /// false when the sprite had more than 255 colors and had to be quantized.
    pub exact_colors: bool,
    pub delay_cs: u16,
}

/// Frame delay in GIF centiseconds for an FPS (browsers ignore delays below 2).
pub fn gif_delay_cs(fps: u32) -> u16 {
    ((100.0 / fps.max(1) as f64).round() as u16).max(2)
}

/// Milliseconds to GIF centiseconds (browsers ignore delays below 2).
pub fn ms_to_gif_cs(ms: u32) -> u16 {
    ((ms as f64 / 10.0).round() as u32).clamp(2, u16::MAX as u32) as u16
}

/// Encode every frame as a looping animated GIF. Pixel art keeps its exact
/// colors (no dithering) as long as it uses at most 255 colors; pixels below
/// 50% alpha become transparent because GIF has 1-bit transparency.
pub fn export_gif_bytes(doc: &CanvasDocument, scale: u32) -> Result<(Vec<u8>, GifInfo), String> {
    let all: Vec<usize> = (0..doc.frames.len()).collect();
    export_gif_frames_bytes(doc, &all, scale)
}

/// GIF of the given frames in play order (a frame may repeat, e.g. ping-pong).
/// Each frame keeps its own duration.
pub fn export_gif_frames_bytes(doc: &CanvasDocument, frame_list: &[usize], scale: u32) -> Result<(Vec<u8>, GifInfo), String> {
    if frame_list.is_empty() {
        return Err("No frames to export".into());
    }
    if let Some(&bad) = frame_list.iter().find(|&&f| f >= doc.frames.len()) {
        return Err(format!("Frame index {} out of range (0..{})", bad, doc.frames.len()));
    }
    let mut frames = Vec::with_capacity(frame_list.len());
    let (mut out_w, mut out_h) = (0, 0);
    for &i in frame_list {
        let comp = doc.composite_frame(i)?;
        let (w, h, rgba) = scale_nearest(&comp, doc.width, doc.height, scale)?;
        out_w = w;
        out_h = h;
        frames.push(rgba);
    }
    if out_w > u16::MAX as u32 || out_h > u16::MAX as u32 {
        return Err("GIF dimensions exceed 65535 px".into());
    }

    // Exact palette: index 0 reserved for transparency.
    let mut has_transparent = false;
    let mut lookup: std::collections::HashMap<[u8; 3], u8> = std::collections::HashMap::new();
    let mut palette: Vec<u8> = vec![0, 0, 0];
    let mut exact = true;
    'scan: for f in &frames {
        for px in f.chunks_exact(4) {
            if px[3] < 128 {
                has_transparent = true;
                continue;
            }
            let key = [px[0], px[1], px[2]];
            if !lookup.contains_key(&key) {
                if lookup.len() >= 255 {
                    exact = false;
                    break 'scan;
                }
                let idx = (lookup.len() + 1) as u8;
                lookup.insert(key, idx);
                palette.extend_from_slice(&key);
            }
        }
    }

    let delays: Vec<u16> = frame_list.iter().map(|&f| ms_to_gif_cs(doc.frame_duration_ms(f))).collect();
    let mut bytes = Vec::new();
    {
        let global: &[u8] = if exact { &palette } else { &[] };
        let mut enc = gif::Encoder::new(&mut bytes, out_w as u16, out_h as u16, global)
            .map_err(|e| format!("GIF encoding failed: {}", e))?;
        enc.set_repeat(gif::Repeat::Infinite)
            .map_err(|e| format!("GIF encoding failed: {}", e))?;
        for (rgba, &delay) in frames.iter().zip(&delays) {
            let mut frame = if exact {
                let indices: Vec<u8> = rgba
                    .chunks_exact(4)
                    .map(|px| if px[3] < 128 { 0 } else { lookup[&[px[0], px[1], px[2]]] })
                    .collect();
                gif::Frame {
                    width: out_w as u16,
                    height: out_h as u16,
                    buffer: std::borrow::Cow::Owned(indices),
                    transparent: if has_transparent { Some(0) } else { None },
                    ..Default::default()
                }
            } else {
                let mut copy = rgba.clone();
                for px in copy.chunks_exact_mut(4) {
                    px[3] = if px[3] < 128 { 0 } else { 255 };
                }
                gif::Frame::from_rgba_speed(out_w as u16, out_h as u16, &mut copy, 10)
            };
            frame.delay = delay;
            frame.dispose = gif::DisposalMethod::Background;
            enc.write_frame(&frame).map_err(|e| format!("GIF encoding failed: {}", e))?;
        }
    }
    let info = GifInfo {
        width: out_w,
        height: out_h,
        frames: frames.len(),
        colors: if exact { lookup.len() } else { 256 },
        exact_colors: exact,
        delay_cs: delays[0],
    };
    Ok((bytes, info))
}

pub fn export_gif_file(doc: &CanvasDocument, scale: u32, path: &Path) -> Result<GifInfo, String> {
    let all: Vec<usize> = (0..doc.frames.len()).collect();
    export_gif_frames_file(doc, &all, scale, path)
}

pub fn export_gif_frames_file(doc: &CanvasDocument, frame_list: &[usize], scale: u32, path: &Path) -> Result<GifInfo, String> {
    let (bytes, info) = export_gif_frames_bytes(doc, frame_list, scale)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write GIF: {}", e))?;
    Ok(info)
}


/// Largest cursor side Windows accepts in a .cur file.
pub const MAX_CURSOR_SIDE: u32 = 256;

/// Encode one RGBA image as a Windows `.cur` file: a 32-bit BGRA bitmap
/// (alpha kept) plus a 1-bit AND mask, with the click point at `hot`.
pub fn encode_cur(width: u32, height: u32, rgba: &[u8], hot: (u32, u32)) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || width > MAX_CURSOR_SIDE || height > MAX_CURSOR_SIDE {
        return Err(format!(
            "Cursor must be 1..={} px per side, got {}x{} (lower the scale)",
            MAX_CURSOR_SIDE, width, height
        ));
    }
    if rgba.len() != (width * height * 4) as usize {
        return Err("RGBA byte length does not match cursor size".to_string());
    }
    if hot.0 >= width || hot.1 >= height {
        return Err(format!("Hotspot {},{} is outside the {}x{} cursor", hot.0, hot.1, width, height));
    }
    let (w, h) = (width as usize, height as usize);
    let xor_len = w * h * 4;
    let mask_stride = w.div_ceil(32) * 4;
    let and_len = mask_stride * h;
    let dib_len = 40 + xor_len + and_len;

    let mut out = Vec::with_capacity(22 + dib_len);
    // ICONDIR: reserved, type 2 = cursor, one image
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    // Directory entry (256 is stored as 0)
    out.push((width % 256) as u8);
    out.push((height % 256) as u8);
    out.push(0); // color count
    out.push(0); // reserved
    out.extend_from_slice(&(hot.0 as u16).to_le_bytes());
    out.extend_from_slice(&(hot.1 as u16).to_le_bytes());
    out.extend_from_slice(&(dib_len as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    // BITMAPINFOHEADER (height counts the XOR and AND halves)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&((height * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((xor_len + and_len) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    // Pixels, bottom-up BGRA
    for y in (0..h).rev() {
        for x in 0..w {
            let i = (y * w + x) * 4;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    // AND mask, bottom-up: 1 = transparent
    for y in (0..h).rev() {
        let mut row = vec![0u8; mask_stride];
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    Ok(out)
}

/// Export one frame as a `.cur`. `hotspot` is in sprite pixels; it lands on
/// the middle of that pixel after scaling.
pub fn export_cur_bytes(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
    hotspot: (u32, u32),
) -> Result<Vec<u8>, String> {
    if hotspot.0 >= doc.width || hotspot.1 >= doc.height {
        return Err(format!(
            "Hotspot {},{} is outside the {}x{} sprite",
            hotspot.0, hotspot.1, doc.width, doc.height
        ));
    }
    let scale = scale.max(1);
    if doc.width * scale > MAX_CURSOR_SIDE || doc.height * scale > MAX_CURSOR_SIDE {
        return Err(format!(
            "Cursor would be {}x{}; Windows cursors max out at {} px (lower the scale)",
            doc.width * scale,
            doc.height * scale,
            MAX_CURSOR_SIDE
        ));
    }
    let composited = doc.composite_frame(frame_idx)?;
    let (w, h, rgba) = scale_nearest(&composited, doc.width, doc.height, scale)?;
    let hot = (hotspot.0 * scale + scale / 2, hotspot.1 * scale + scale / 2);
    encode_cur(w, h, &rgba, hot)
}

pub fn export_cur_file(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
    hotspot: (u32, u32),
    path: &Path,
) -> Result<(), String> {
    let bytes = export_cur_bytes(doc, frame_idx, scale, hotspot)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write cursor: {}", e))
}

/// Parse "x,y" (also "x y" or "x;y").
pub fn parse_hotspot(s: &str) -> Option<(u32, u32)> {
    let mut it = s.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|p| !p.is_empty());
    let x = it.next()?.trim().parse().ok()?;
    let y = it.next()?.trim().parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((x, y))
}

/// Which frames an export covers: all of them, or one tag's.
/// Returns (sheet order, play order).
pub fn export_frames(doc: &CanvasDocument, tag: Option<&str>) -> Result<(Vec<usize>, Vec<usize>), String> {
    match tag {
        None => {
            let all: Vec<usize> = (0..doc.frames.len()).collect();
            Ok((all.clone(), all))
        }
        Some(name) => {
            let t = doc.tag(name)?;
            Ok((t.range(), t.play_order()))
        }
    }
}

/// Sprite-sheet metadata in Aseprite's "array" JSON layout, which Godot,
/// Unity, Phaser and most engines' importers already read. Tags whose frames
/// are all in the sheet are listed with sheet-relative indices.
pub fn sprite_sheet_json(
    doc: &CanvasDocument,
    frame_list: &[usize],
    scale: u32,
    columns: Option<u32>,
    image_name: &str,
) -> serde_json::Value {
    use serde_json::json;
    let n = frame_list.len().max(1) as u32;
    let cols = columns.unwrap_or(n).max(1);
    let rows = n.div_ceil(cols);
    let (fw, fh) = (doc.width * scale, doc.height * scale);
    let stem = Path::new(image_name).file_stem().and_then(|s| s.to_str()).unwrap_or("sprite");
    let frames: Vec<_> = frame_list
        .iter()
        .enumerate()
        .map(|(i, &f)| {
            let (x, y) = ((i as u32 % cols) * fw, (i as u32 / cols) * fh);
            json!({
                "filename": format!("{} {}", stem, f),
                "frame": { "x": x, "y": y, "w": fw, "h": fh },
                "rotated": false,
                "trimmed": false,
                "spriteSourceSize": { "x": 0, "y": 0, "w": fw, "h": fh },
                "sourceSize": { "w": fw, "h": fh },
                "duration": doc.frame_duration_ms(f)
            })
        })
        .collect();
    let pos = |f: usize| frame_list.iter().position(|&x| x == f);
    let tags: Vec<_> = doc
        .tags
        .iter()
        .filter(|t| (t.from..=t.to).all(|f| pos(f).is_some()))
        .map(|t| {
            json!({
                "name": t.name,
                "from": pos(t.from).unwrap_or(0),
                "to": pos(t.to).unwrap_or(0),
                "direction": t.direction.aseprite_name()
            })
        })
        .collect();
    json!({
        "frames": frames,
        "meta": {
            "app": "Pivxel",
            "version": env!("CARGO_PKG_VERSION"),
            "image": image_name,
            "format": "RGBA8888",
            "size": { "w": cols * fw, "h": rows * fh },
            "scale": scale.to_string(),
            "frameTags": tags
        }
    })
}

/// Write a sheet PNG of `frame_list` and, if asked, its JSON next to it
/// (same name, .json). Returns the JSON path when one was written.
pub fn export_sprite_sheet_frames_file(
    doc: &CanvasDocument,
    frame_list: &[usize],
    scale: u32,
    columns: Option<u32>,
    path: &Path,
    with_json: bool,
) -> Result<Option<std::path::PathBuf>, String> {
    let (w, h, rgba) = render_sprite_sheet_frames(doc, frame_list, scale, columns)?;
    let bytes = encode_rgba_png(w, h, &rgba)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write sprite sheet PNG: {}", e))?;
    if !with_json {
        return Ok(None);
    }
    let image_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("sheet.png");
    let meta = sprite_sheet_json(doc, frame_list, scale, columns, image_name);
    let json_path = path.with_extension("json");
    let text = serde_json::to_string_pretty(&meta).map_err(|e| format!("JSON encoding failed: {}", e))?;
    std::fs::write(&json_path, text).map_err(|e| format!("Failed to write sprite sheet JSON: {}", e))?;
    Ok(Some(json_path))
}

#[cfg(test)]
mod tag_export_tests {
    use super::*;
    use crate::canvas::TagDirection;

    fn tagged_doc() -> CanvasDocument {
        let mut doc = CanvasDocument::new_canvas(2, 2, RgbaColor::TRANSPARENT).unwrap();
        for _ in 0..4 {
            doc.add_frame();
        }
        doc.set_tag("idle", 0, 1, TagDirection::Forward).unwrap();
        doc.set_tag("walk", 2, 4, TagDirection::PingPong).unwrap();
        doc.set_frame_duration(3, Some(200)).unwrap();
        doc.set_fps(10);
        doc
    }

    #[test]
    fn tag_selects_sheet_and_play_frames() {
        let doc = tagged_doc();
        let (sheet, play) = export_frames(&doc, Some("walk")).unwrap();
        assert_eq!(sheet, vec![2, 3, 4]);
        assert_eq!(play, vec![2, 3, 4, 3]);
        assert!(export_frames(&doc, Some("run")).is_err());
        assert_eq!(export_frames(&doc, None).unwrap().0.len(), 5);
    }

    #[test]
    fn sheet_json_has_rects_durations_and_relative_tags() {
        let doc = tagged_doc();
        let v = sprite_sheet_json(&doc, &[2, 3, 4], 2, Some(2), "walk.png");
        assert_eq!(v["frames"].as_array().unwrap().len(), 3);
        assert_eq!(v["frames"][1]["frame"]["x"], 4);
        assert_eq!(v["frames"][2]["frame"]["y"], 4);
        assert_eq!(v["frames"][0]["duration"], 100);
        assert_eq!(v["frames"][1]["duration"], 200);
        assert_eq!(v["meta"]["size"]["w"], 8);
        let tags = v["meta"]["frameTags"].as_array().unwrap();
        assert_eq!(tags.len(), 1, "idle is not in this sheet");
        assert_eq!(tags[0]["name"], "walk");
        assert_eq!((tags[0]["from"].as_u64(), tags[0]["to"].as_u64()), (Some(0), Some(2)));
        assert_eq!(tags[0]["direction"], "pingpong");
    }

    #[test]
    fn gif_uses_per_frame_durations_and_play_order() {
        let doc = tagged_doc();
        let (_, play) = export_frames(&doc, Some("walk")).unwrap();
        let (bytes, info) = export_gif_frames_bytes(&doc, &play, 1).unwrap();
        assert_eq!(info.frames, 4);
        let mut dec = gif::DecodeOptions::new().read_info(std::io::Cursor::new(bytes)).unwrap();
        let mut delays = Vec::new();
        while let Some(f) = dec.read_next_frame().unwrap() {
            delays.push(f.delay);
        }
        assert_eq!(delays, vec![10, 20, 10, 20]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_nearest_and_sprite_sheet_export() {
        let mut doc = CanvasDocument::new_canvas(2, 2, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(255, 0, 0);
        let blue = RgbaColor::rgb(0, 0, 255);
        doc.set_pixel(0, 0, red);
        doc.add_frame();
        doc.set_pixel(1, 1, blue);

        for scale in EXPORT_SCALE_PRESETS {
            let png = export_frame_png_bytes(&doc, 0, scale).unwrap();
            let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
            assert_eq!(decoded.dimensions(), (2 * scale, 2 * scale));
            assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
            assert_eq!(decoded.get_pixel(scale - 1, scale - 1).0, [255, 0, 0, 255]);
            assert_eq!(decoded.get_pixel(scale, 0).0, [0, 0, 0, 0]);
        }

        assert!(render_sprite_sheet(&doc, 2, Some(0)).is_err());
        let sheet_png = export_sprite_sheet_png_bytes(&doc, 2, None).unwrap();
        let sheet_img = image::load_from_memory(&sheet_png).unwrap().to_rgba8();
        assert_eq!(sheet_img.dimensions(), (8, 4));
        assert_eq!(sheet_img.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(sheet_img.get_pixel(6, 2).0, [0, 0, 255, 255]);
    }

    #[test]
    fn export_rejects_excessive_pixel_budgets() {
        let doc = CanvasDocument::new_canvas(1, 1, RgbaColor::BLACK).unwrap();
        let err = render_sprite_sheet(&doc, 1, Some(u32::MAX)).unwrap_err();
        assert!(err.contains("maximum export pixel limit"));

        let pixels = vec![RgbaColor::BLACK; 2];
        let scale_err = scale_nearest(&pixels, 2, 1, 10_000).unwrap_err();
        assert!(scale_err.contains("maximum export pixel limit"));
    }
}

#[cfg(test)]
mod gif_tests {
    use super::*;

    #[test]
    fn gif_keeps_exact_colors_frames_and_transparency() {
        let mut doc = CanvasDocument::new_canvas(4, 4, RgbaColor::TRANSPARENT).unwrap();
        let red = RgbaColor::rgb(200, 30, 40);
        let blue = RgbaColor::rgb(20, 60, 230);
        doc.set_pixel(0, 0, red);
        doc.add_frame();
        doc.set_pixel(3, 3, blue);
        doc.set_fps(10);

        let (bytes, info) = export_gif_bytes(&doc, 2).unwrap();
        assert_eq!((info.width, info.height, info.frames), (8, 8, 2));
        assert!(info.exact_colors);
        assert_eq!(info.colors, 2);
        assert_eq!(info.delay_cs, 10);

        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(std::io::Cursor::new(bytes)).unwrap();
        let f0 = dec.read_next_frame().unwrap().unwrap().clone();
        assert_eq!(f0.delay, 10);
        assert_eq!(&f0.buffer[0..4], &[200, 30, 40, 255]);
        assert_eq!(f0.buffer[(2 * 8 + 2) * 4 + 3], 0, "empty pixel must be transparent");
        let f1 = dec.read_next_frame().unwrap().unwrap().clone();
        let last = ((7 * 8) + 7) * 4;
        assert_eq!(&f1.buffer[last..last + 4], &[20, 60, 230, 255]);
        assert!(dec.read_next_frame().unwrap().is_none());
    }

    #[test]
    fn cur_export_layout_hotspot_and_mask() {
        let mut doc = CanvasDocument::new_canvas(3, 2, RgbaColor::TRANSPARENT).unwrap();
        doc.set_pixel(0, 0, RgbaColor::rgb(10, 20, 30));
        let cur = export_cur_bytes(&doc, 0, 2, (0, 1)).unwrap();
        // Header: type 2, one image, 6x4, hotspot at the middle of pixel (0,1) -> (1,3)
        assert_eq!(&cur[0..6], &[0, 0, 2, 0, 1, 0]);
        assert_eq!((cur[6], cur[7]), (6, 4));
        assert_eq!(u16::from_le_bytes([cur[10], cur[11]]), 1);
        assert_eq!(u16::from_le_bytes([cur[12], cur[13]]), 3);
        let dib_len = u32::from_le_bytes(cur[14..18].try_into().unwrap()) as usize;
        assert_eq!(cur.len(), 22 + dib_len);
        // Top-left pixel is stored in the last XOR row (bottom-up), as BGRA
        let xor = 22 + 40;
        let top_row = xor + 3 * 6 * 4;
        assert_eq!(&cur[top_row..top_row + 4], &[30, 20, 10, 255]);
        // AND mask: top row has two opaque pixels then four transparent ones
        let and = xor + 6 * 4 * 4;
        assert_eq!(cur[and + 3 * 4], 0b0011_1100);
        assert_eq!(cur[and], 0b1111_1100);
        assert!(export_cur_bytes(&doc, 0, 1, (3, 0)).is_err());
        assert!(export_cur_bytes(&doc, 0, 100, (0, 0)).is_err());
        assert_eq!(parse_hotspot(" 4, 7 "), Some((4, 7)));
        assert_eq!(parse_hotspot("4"), None);
    }
}

// ---------------- tilemaps ----------------

pub struct TilemapExportInfo {
    pub image_path: std::path::PathBuf,
    pub layers: usize,
    pub tiles: usize,
    pub cols: u32,
    pub rows: u32,
}

/// Write the tileset as a PNG next to `map_path` and the frame's tilemap layers
/// as a Tiled JSON map (.tmj), which Godot, Unity and MonoGame importers read.
pub fn export_tilemap_files(
    doc: &CanvasDocument,
    frame_idx: usize,
    scale: u32,
    map_path: &Path,
) -> Result<TilemapExportInfo, String> {
    let ts = doc.tileset.as_ref().ok_or("This sprite has no tileset")?;
    let frame = doc.frames.get(frame_idx).ok_or("Frame out of range")?;
    let tile_layers: Vec<_> = frame.layers.iter().filter(|l| l.tiles.is_some()).collect();
    if tile_layers.is_empty() {
        return Err("No tilemap layers to export".into());
    }
    if !(1..=8).contains(&scale) {
        return Err("Scale must be between 1 and 8".into());
    }
    let n = ts.tiles.len().max(1);
    let columns = ((n as f64).sqrt().ceil() as u32).clamp(1, 16);
    let sheet_rows = (n as u32).div_ceil(columns);
    let (sw, sh) = (columns * ts.tile_w, sheet_rows * ts.tile_h);
    let mut sheet = vec![RgbaColor::TRANSPARENT; (sw * sh) as usize];
    for (i, tile) in ts.tiles.iter().enumerate() {
        let (ox, oy) = ((i as u32 % columns) * ts.tile_w, (i as u32 / columns) * ts.tile_h);
        for y in 0..ts.tile_h {
            for x in 0..ts.tile_w {
                sheet[((oy + y) * sw + ox + x) as usize] = tile[(y * ts.tile_w + x) as usize];
            }
        }
    }
    let (iw, ih, rgba) = scale_nearest(&sheet, sw, sh, scale)?;
    let png = encode_rgba_png(iw, ih, &rgba)?;
    let image_path = map_path.with_extension("png");
    let image_name = image_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "tileset.png".into());

    let first = tile_layers[0].tiles.as_ref().expect("filtered");
    let (cols, rows) = (first.cols, first.rows);
    let layers: Vec<serde_json::Value> = tile_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let g = l.tiles.as_ref().expect("filtered");
            serde_json::json!({
                "id": i + 1, "name": l.name, "type": "tilelayer",
                "width": g.cols, "height": g.rows, "x": 0, "y": 0,
                "opacity": l.opacity as f64 / 255.0, "visible": l.visible,
                "data": g.cells,
            })
        })
        .collect();
    let map = serde_json::json!({
        "type": "map", "version": "1.10", "tiledversion": "1.10.2",
        "orientation": "orthogonal", "renderorder": "right-down", "infinite": false,
        "width": cols, "height": rows,
        "tilewidth": ts.tile_w * scale, "tileheight": ts.tile_h * scale,
        "nextlayerid": layers.len() + 1, "nextobjectid": 1,
        "layers": layers,
        "tilesets": [{
            "firstgid": 1, "name": "tiles", "image": image_name,
            "imagewidth": iw, "imageheight": ih,
            "tilewidth": ts.tile_w * scale, "tileheight": ts.tile_h * scale,
            "tilecount": ts.tiles.len(), "columns": columns, "margin": 0, "spacing": 0,
            "tiles": ts.anims.iter().map(|a| serde_json::json!({
                "id": a.tile - 1,
                "animation": a.frames.iter().map(|f| serde_json::json!({ "tileid": f - 1, "duration": a.ms })).collect::<Vec<_>>()
            })).collect::<Vec<_>>()
        }]
    });
    if let Some(parent) = map_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(&image_path, png).map_err(|e| format!("Failed to write tileset PNG: {}", e))?;
    let text = serde_json::to_vec_pretty(&map).map_err(|e| e.to_string())?;
    std::fs::write(map_path, text).map_err(|e| format!("Failed to write map: {}", e))?;
    Ok(TilemapExportInfo { image_path, layers: tile_layers.len(), tiles: ts.tiles.len(), cols, rows })
}

/// Render `angles` evenly spaced 2.5D sprite-stack rotations of `frame_idx` into
/// a horizontal (or `columns`-wide) sprite sheet.
/// Returns `(sheet_w, sheet_h, frame_w, frame_h, rgba)`.
pub fn render_stack_turntable_sheet(
    doc: &CanvasDocument,
    frame_idx: usize,
    angles: u32,
    start_deg: f32,
    opts: crate::canvas::StackOptions,
    scale: u32,
    columns: Option<u32>,
) -> Result<(u32, u32, u32, u32, Vec<u8>), String> {
    if scale == 0 {
        return Err("Scale factor must be >= 1".to_string());
    }
    if angles == 0 || angles > 360 {
        return Err("Angles must be between 1 and 360".to_string());
    }
    if columns == Some(0) {
        return Err("Sprite sheet columns must be >= 1".to_string());
    }

    let (base_w, base_h) = crate::canvas::stack::stack_dimensions(doc, frame_idx, opts.step)?;
    let fw = base_w.checked_mul(scale).ok_or_else(|| "Scaled width overflow".to_string())?;
    let fh = base_h.checked_mul(scale).ok_or_else(|| "Scaled height overflow".to_string())?;
    let cols = columns.unwrap_or(angles);
    let rows = angles.div_ceil(cols);
    let sheet_w = cols.checked_mul(fw).ok_or_else(|| "Sheet width overflow".to_string())?;
    let sheet_h = rows.checked_mul(fh).ok_or_else(|| "Sheet height overflow".to_string())?;
    let total_pixels = (sheet_w as usize)
        .checked_mul(sheet_h as usize)
        .ok_or_else(|| "Sheet buffer size overflow".to_string())?;
    if total_pixels > MAX_EXPORT_PIXELS {
        return Err("Turntable sheet dimensions exceed maximum export pixel limit".to_string());
    }

    let mut sheet = vec![0u8; total_pixels * 4];
    let deg_list = crate::canvas::stack::turntable_angles(angles, start_deg);
    let row_bytes = (fw as usize) * 4;
    let sheet_stride = (sheet_w as usize) * 4;

    for (idx, deg) in deg_list.into_iter().enumerate() {
        let mut o = opts;
        o.angle_deg = deg;
        let stack = crate::canvas::stack::render_stack(doc, frame_idx, o)?;
        let (_, _, rgba) = scale_nearest(&stack.pixels, stack.width, stack.height, scale)?;
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let dst_x = (col * fw) as usize * 4;
        let dst_y = (row * fh) as usize;
        for y in 0..fh as usize {
            let src_start = y * row_bytes;
            let dst_start = (dst_y + y) * sheet_stride + dst_x;
            sheet[dst_start..dst_start + row_bytes].copy_from_slice(&rgba[src_start..src_start + row_bytes]);
        }
    }

    Ok((sheet_w, sheet_h, fw, fh, sheet))
}

/// Export a 2.5D sprite-stack turntable sprite sheet PNG.
/// Returns `(sheet_w, sheet_h, frame_w, frame_h)`.
pub fn export_stack_turntable_sheet_file(
    doc: &CanvasDocument,
    frame_idx: usize,
    angles: u32,
    start_deg: f32,
    opts: crate::canvas::StackOptions,
    scale: u32,
    columns: Option<u32>,
    path: &Path,
) -> Result<(u32, u32, u32, u32), String> {
    let (sw, sh, fw, fh, rgba) =
        render_stack_turntable_sheet(doc, frame_idx, angles, start_deg, opts, scale, columns)?;
    let png = encode_rgba_png(sw, sh, &rgba)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, png).map_err(|e| format!("Failed to write turntable PNG: {}", e))?;
    Ok((sw, sh, fw, fh))
}

/// Aseprite-compatible array JSON metadata for a 2.5D turntable sprite sheet.
pub fn stack_turntable_json(
    frame_w: u32,
    frame_h: u32,
    angles: &[f32],
    columns: Option<u32>,
    image_name: &str,
    fps: u32,
) -> serde_json::Value {
    use serde_json::json;
    let n = angles.len().max(1) as u32;
    let cols = columns.unwrap_or(n).max(1);
    let rows = n.div_ceil(cols);
    let dur_ms = (1000.0 / fps.max(1) as f64).round() as u32;
    let frames: Vec<serde_json::Value> = angles
        .iter()
        .enumerate()
        .map(|(i, deg)| {
            let x = (i as u32 % cols) * frame_w;
            let y = (i as u32 / cols) * frame_h;
            json!({
                "filename": format!("angle_{:03}", deg.round() as i32 % 360),
                "angle": deg,
                "frame": { "x": x, "y": y, "w": frame_w, "h": frame_h },
                "rotated": false,
                "trimmed": false,
                "spriteSourceSize": { "x": 0, "y": 0, "w": frame_w, "h": frame_h },
                "sourceSize": { "w": frame_w, "h": frame_h },
                "duration": dur_ms,
            })
        })
        .collect();
    json!({
        "frames": frames,
        "meta": {
            "app": "Pivxel",
            "version": env!("CARGO_PKG_VERSION"),
            "image": image_name,
            "format": "RGBA8888",
            "size": { "w": cols * frame_w, "h": rows * frame_h },
            "scale": "1",
        }
    })
}

/// Encode a 2.5D sprite-stack spinning turntable as a looping animated GIF.
pub fn export_stack_turntable_gif_bytes(
    doc: &CanvasDocument,
    frame_idx: usize,
    angles: u32,
    start_deg: f32,
    opts: crate::canvas::StackOptions,
    scale: u32,
    fps: u32,
) -> Result<(Vec<u8>, GifInfo), String> {
    if scale == 0 {
        return Err("Scale factor must be >= 1".to_string());
    }
    if angles == 0 || angles > 360 {
        return Err("Angles must be between 1 and 360".to_string());
    }

    let deg_list = crate::canvas::stack::turntable_angles(angles, start_deg);
    let mut frames = Vec::with_capacity(deg_list.len());
    let (mut out_w, mut out_h) = (0u32, 0u32);
    for deg in deg_list {
        let mut o = opts;
        o.angle_deg = deg;
        let stack = crate::canvas::stack::render_stack(doc, frame_idx, o)?;
        let (w, h, rgba) = scale_nearest(&stack.pixels, stack.width, stack.height, scale)?;
        out_w = w;
        out_h = h;
        frames.push(rgba);
    }
    if out_w > u16::MAX as u32 || out_h > u16::MAX as u32 {
        return Err("GIF dimensions exceed 65535 px".into());
    }

    let mut has_transparent = false;
    let mut lookup: std::collections::HashMap<[u8; 3], u8> = std::collections::HashMap::new();
    let mut palette: Vec<u8> = vec![0, 0, 0];
    let mut exact = true;
    'scan: for f in &frames {
        for px in f.chunks_exact(4) {
            if px[3] < 128 {
                has_transparent = true;
                continue;
            }
            let key = [px[0], px[1], px[2]];
            if !lookup.contains_key(&key) {
                if lookup.len() >= 255 {
                    exact = false;
                    break 'scan;
                }
                let idx = (lookup.len() + 1) as u8;
                lookup.insert(key, idx);
                palette.extend_from_slice(&key);
            }
        }
    }

    let delay = gif_delay_cs(fps);
    let mut bytes = Vec::new();
    {
        let global: &[u8] = if exact { &palette } else { &[] };
        let mut enc = gif::Encoder::new(&mut bytes, out_w as u16, out_h as u16, global)
            .map_err(|e| format!("GIF encoding failed: {}", e))?;
        enc.set_repeat(gif::Repeat::Infinite)
            .map_err(|e| format!("GIF encoding failed: {}", e))?;
        for rgba in &frames {
            let mut frame = if exact {
                let indices: Vec<u8> = rgba
                    .chunks_exact(4)
                    .map(|px| if px[3] < 128 { 0 } else { lookup[&[px[0], px[1], px[2]]] })
                    .collect();
                gif::Frame {
                    width: out_w as u16,
                    height: out_h as u16,
                    buffer: std::borrow::Cow::Owned(indices),
                    transparent: if has_transparent { Some(0) } else { None },
                    ..Default::default()
                }
            } else {
                let mut copy = rgba.clone();
                for px in copy.chunks_exact_mut(4) {
                    px[3] = if px[3] < 128 { 0 } else { 255 };
                }
                gif::Frame::from_rgba_speed(out_w as u16, out_h as u16, &mut copy, 10)
            };
            frame.delay = delay;
            frame.dispose = gif::DisposalMethod::Background;
            enc.write_frame(&frame).map_err(|e| format!("GIF encoding failed: {}", e))?;
        }
    }

    let info = GifInfo {
        width: out_w,
        height: out_h,
        frames: frames.len(),
        colors: if exact { lookup.len() } else { 256 },
        exact_colors: exact,
        delay_cs: delay,
    };
    Ok((bytes, info))
}

pub fn export_stack_turntable_gif_file(
    doc: &CanvasDocument,
    frame_idx: usize,
    angles: u32,
    start_deg: f32,
    opts: crate::canvas::StackOptions,
    scale: u32,
    fps: u32,
    path: &Path,
) -> Result<GifInfo, String> {
    let (bytes, info) =
        export_stack_turntable_gif_bytes(doc, frame_idx, angles, start_deg, opts, scale, fps)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write turntable GIF: {}", e))?;
    Ok(info)
}
