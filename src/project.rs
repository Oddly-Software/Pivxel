//! Opening/saving sprites from the GUI and the recent-files list.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::canvas::reference::load_png_pixels;
use crate::canvas::{BlendMode, CanvasDocument, ColorMode, Frame, Layer, Palette, RgbaColor};

pub const PROJECT_EXT: &str = "pivxel";
pub const BINARY_EXT: &str = "pvx";
pub const MAX_RECENT: usize = 12;

const PVX_MAGIC: &[u8; 4] = b"PVXL";
const PVX_VERSION: u16 = 1;
const PVX_FLAG_ZLIB: u16 = 1;

#[derive(Serialize, Deserialize)]
struct PvxLayerMeta {
    name: String,
    visible: bool,
    opacity: u8,
    locked: bool,
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    blend: BlendMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tiles: Option<crate::canvas::tilemap::TileGrid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<crate::canvas::TextObject>,
}

#[derive(Serialize, Deserialize)]
struct PvxFrameMeta {
    layers: Vec<PvxLayerMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct PvxMeta {
    width: u32,
    height: u32,
    active_frame: usize,
    active_layer: usize,
    palette: Palette,
    fps: u32,
    #[serde(default)]
    color_mode: ColorMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tileset: Option<crate::canvas::tilemap::Tileset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<crate::canvas::AnimationTag>,
    frames: Vec<PvxFrameMeta>,
}

pub fn is_binary_project_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(BINARY_EXT))
        .unwrap_or(false)
}

/// Encode a `CanvasDocument` into Pivxel's compact binary `.pvx` format:
/// `PVXL` magic + version + flags + zlib-compressed (metadata JSON + raw packed RGBA layers).
pub fn encode_binary_project(doc: &CanvasDocument) -> Result<Vec<u8>, String> {
    validate_project(doc)?;
    let meta = PvxMeta {
        width: doc.width,
        height: doc.height,
        active_frame: doc.active_frame,
        active_layer: doc.active_layer,
        palette: doc.palette.clone(),
        fps: doc.fps,
        color_mode: doc.color_mode,
        tileset: doc.tileset.clone(),
        tags: doc.tags.clone(),
        frames: doc
            .frames
            .iter()
            .map(|f| PvxFrameMeta {
                duration_ms: f.duration_ms,
                layers: f
                    .layers
                    .iter()
                    .map(|l| PvxLayerMeta {
                        name: l.name.clone(),
                        visible: l.visible,
                        opacity: l.opacity,
                        locked: l.locked,
                        blend: l.blend,
                        tiles: l.tiles.clone(),
                        text: l.text.clone(),
                    })
                    .collect(),
            })
            .collect(),
    };
    let meta_bytes =
        serde_json::to_vec(&meta).map_err(|e| format!("Binary metadata serialization failed: {}", e))?;
    let meta_len = u32::try_from(meta_bytes.len())
        .map_err(|_| "Binary metadata exceeds 4 GiB limit".to_string())?;

    let pixel_count = (doc.width as usize) * (doc.height as usize);
    let total_layers: usize = doc.frames.iter().map(|f| f.layers.len()).sum();
    let mut raw = Vec::with_capacity(4 + meta_bytes.len() + total_layers * pixel_count * 4);
    raw.extend_from_slice(&meta_len.to_le_bytes());
    raw.extend_from_slice(&meta_bytes);
    for frame in &doc.frames {
        for layer in &frame.layers {
            for px in &layer.pixels {
                raw.extend_from_slice(&[px.r, px.g, px.b, px.a]);
            }
        }
    }

    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let mut out = Vec::with_capacity(8 + compressed.len());
    out.extend_from_slice(PVX_MAGIC);
    out.extend_from_slice(&PVX_VERSION.to_le_bytes());
    out.extend_from_slice(&PVX_FLAG_ZLIB.to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Decode a binary `.pvx` buffer back into a `CanvasDocument`.
pub fn decode_binary_project(bytes: &[u8]) -> Result<CanvasDocument, String> {
    if bytes.len() < 8 || &bytes[0..4] != PVX_MAGIC {
        return Err("Not a valid Pivxel binary (.pvx) file".to_string());
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != PVX_VERSION {
        return Err(format!("Unsupported .pvx version {} (expected {})", version, PVX_VERSION));
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    let payload: std::borrow::Cow<'_, [u8]> = if (flags & PVX_FLAG_ZLIB) != 0 {
        let decompressed = miniz_oxide::inflate::decompress_to_vec_zlib(&bytes[8..])
            .map_err(|e| format!("Failed to decompress .pvx payload: {:?}", e))?;
        std::borrow::Cow::Owned(decompressed)
    } else {
        std::borrow::Cow::Borrowed(&bytes[8..])
    };

    if payload.len() < 4 {
        return Err("Corrupt .pvx file: missing metadata length".to_string());
    }
    let meta_len = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
    let meta_end = 4usize
        .checked_add(meta_len)
        .ok_or_else(|| "Corrupt .pvx file: metadata length overflow".to_string())?;
    if payload.len() < meta_end {
        return Err("Corrupt .pvx file: truncated metadata".to_string());
    }
    let meta: PvxMeta = serde_json::from_slice(&payload[4..meta_end])
        .map_err(|e| format!("Corrupt .pvx metadata: {}", e))?;

    CanvasDocument::validate_dimensions(meta.width, meta.height)?;
    let pixel_count = (meta.width as usize) * (meta.height as usize);
    let layer_bytes = pixel_count
        .checked_mul(4)
        .ok_or_else(|| "Corrupt .pvx file: pixel buffer size overflow".to_string())?;

    let mut offset = meta_end;
    let mut frames = Vec::with_capacity(meta.frames.len());
    for fm in meta.frames {
        let mut layers = Vec::with_capacity(fm.layers.len());
        for lm in fm.layers {
            let next_offset = offset
                .checked_add(layer_bytes)
                .ok_or_else(|| "Corrupt .pvx file: pixel offset overflow".to_string())?;
            if payload.len() < next_offset {
                return Err("Corrupt .pvx file: truncated pixel data".to_string());
            }
            let slice = &payload[offset..next_offset];
            let mut pixels = Vec::with_capacity(pixel_count);
            for ch in slice.chunks_exact(4) {
                pixels.push(RgbaColor::new(ch[0], ch[1], ch[2], ch[3]));
            }
            offset = next_offset;
            layers.push(Layer {
                name: lm.name,
                visible: lm.visible,
                pixels,
                opacity: lm.opacity,
                locked: lm.locked,
                blend: lm.blend,
                tiles: lm.tiles,
                text: lm.text,
            });
        }
        frames.push(Frame { layers, duration_ms: fm.duration_ms });
    }

    Ok(CanvasDocument {
        width: meta.width,
        height: meta.height,
        frames,
        active_frame: meta.active_frame,
        active_layer: meta.active_layer,
        palette: meta.palette,
        fps: meta.fps,
        color_mode: meta.color_mode,
        tileset: meta.tileset,
        tags: meta.tags,
        origin: (0, 0),
    })
}

pub fn validate_project(doc: &CanvasDocument) -> Result<(), String> {
    CanvasDocument::validate_dimensions(doc.width, doc.height)?;
    let len = (doc.width as usize) * (doc.height as usize);
    if doc.frames.is_empty()
        || doc
            .frames
            .iter()
            .any(|f| f.layers.is_empty() || f.layers.iter().any(|l| l.pixels.len() != len))
    {
        return Err("Project must contain at least one frame and valid layer pixel buffers".into());
    }
    let layer_count = doc.frames[0].layers.len();
    if doc.frames.iter().any(|f| f.layers.len() != layer_count) {
        return Err("Every frame must have the same layers".into());
    }
    Ok(())
}

/// Clamp selections after loading so the document is always usable.
pub fn normalize(doc: &mut CanvasDocument) {
    doc.active_frame = doc.active_frame.min(doc.frames.len() - 1);
    doc.active_layer = doc.active_layer.min(doc.frames[doc.active_frame].layers.len() - 1);
    doc.fps = doc.fps.clamp(1, 24);
    if doc.palette.colors.is_empty() {
        doc.palette = Palette::default();
    }
    let (width, height) = (doc.width, doc.height);
    for layer in doc.frames.iter_mut().flat_map(|f| f.layers.iter_mut()) {
        if let Some(text) = layer.text.as_mut() {
            text.scale = text.scale.clamp(1, 8);
            text.scale_tenths = text.scale_tenths.map(|scale| scale.clamp(1, 80));
            layer.pixels = text.rasterize(width, height);
        }
    }
    doc.normalize_tilemaps();
    doc.normalize_tags();
}

pub fn load_project(path: &Path) -> Result<CanvasDocument, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Failed to read project: {}", e))?;
    let mut doc: CanvasDocument = if bytes.starts_with(PVX_MAGIC) {
        decode_binary_project(&bytes)?
    } else {
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid Pivxel project: {}", e))?
    };
    validate_project(&doc)?;
    normalize(&mut doc);
    Ok(doc)
}

pub fn save_project(doc: &CanvasDocument, path: &Path) -> Result<(), String> {
    let bytes = if is_binary_project_path(path) {
        encode_binary_project(doc)?
    } else {
        serde_json::to_vec_pretty(doc).map_err(|e| format!("Project serialization failed: {}", e))?
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create folder: {}", e))?;
        }
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to save project: {}", e))
}

/// A PNG becomes a one-frame, one-layer sprite of the same size.
pub fn load_png_as_document(path: &Path) -> Result<CanvasDocument, String> {
    let (w, h, pixels) = load_png_pixels(path)?;
    CanvasDocument::validate_dimensions(w, h)
        .map_err(|_| format!("Image is {}x{}; Pivxel sprites can be at most 512x512", w, h))?;
    let mut doc = CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT)?;
    doc.frames = vec![Frame {
        layers: vec![Layer { pixels, ..Layer::new("Layer 1", 0, 0, RgbaColor::TRANSPARENT) }],
        duration_ms: None,
    }];
    Ok(doc)
}

/// Open a .pivxel/.json project, a .png image or an .aseprite/.ase file.
pub fn open_any(path: &Path) -> Result<CanvasDocument, String> {
    open_any_with_notes(path).map(|(doc, _)| doc)
}

/// Like `open_any`, plus what an import could not carry over (Aseprite).
pub fn open_any_with_notes(path: &Path) -> Result<(CanvasDocument, Vec<String>), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => load_png_as_document(path).map(|d| (d, Vec::new())),
        "aseprite" | "ase" => {
            let (mut doc, notes) = crate::aseprite::load_aseprite(path)?;
            normalize(&mut doc);
            Ok((doc, notes.skipped))
        }
        _ => load_project(path).map(|d| (d, Vec::new())),
    }
}

/// True when saving to this path writes a project (otherwise it's an image the
/// user opened, and Save must ask for a project path instead of overwriting the PNG).
pub fn is_project_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            e.eq_ignore_ascii_case(PROJECT_EXT)
                || e.eq_ignore_ascii_case(BINARY_EXT)
                || e.eq_ignore_ascii_case("json")
        })
        .unwrap_or(false)
}

pub fn display_name(path: Option<&Path>) -> String {
    path.and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".into())
}

// ---------------- recent files ----------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentFiles {
    pub files: Vec<PathBuf>,
}

pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PIVXEL_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Pivxel"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("pivxel"))
    }
}

impl RecentFiles {
    fn path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("recent.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(bytes) = serde_json::to_vec_pretty(self) {
                let _ = std::fs::write(p, bytes);
            }
        }
    }

    pub fn push(&mut self, path: &Path) {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let abs = strip_verbatim(abs);
        self.files.retain(|p| p != &abs);
        self.files.insert(0, abs);
        self.files.truncate(MAX_RECENT);
    }

    pub fn remove(&mut self, path: &Path) {
        self.files.retain(|p| p != path);
    }

    /// Unique parent folders, most recent first.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for f in &self.files {
            if let Some(parent) = f.parent() {
                if !out.iter().any(|p| p == parent) {
                    out.push(parent.to_path_buf());
                }
            }
        }
        out
    }
}

/// `canonicalize` on Windows returns `\\?\C:\...`; show and store the normal form.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_round_trip_and_png_open() {
        let dir = std::env::temp_dir().join("pivxel_project_test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut doc = CanvasDocument::new_canvas(3, 2, RgbaColor::TRANSPARENT).unwrap();
        doc.set_pixel(1, 1, RgbaColor::rgb(9, 8, 7));
        let p = dir.join("a.pivxel");
        save_project(&doc, &p).unwrap();
        assert_eq!(open_any(&p).unwrap(), doc);

        let png = dir.join("a.png");
        crate::export::export_frame_png_file(&doc, 0, 1, &png).unwrap();
        let from_png = open_any(&png).unwrap();
        assert_eq!((from_png.width, from_png.height), (3, 2));
        assert_eq!(from_png.get_pixel(1, 1), Some(RgbaColor::rgb(9, 8, 7)));
        assert!(!is_project_path(&png));
    }

    #[test]
    fn blend_mode_round_trips_and_defaults_to_normal() {
        use crate::canvas::BlendMode;
        let dir = std::env::temp_dir().join("pivxel_project_blend_test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut doc = CanvasDocument::new_canvas(2, 2, RgbaColor::WHITE).unwrap();
        doc.manage_layer("create", "Shade").unwrap();
        doc.set_layer_blend(1, BlendMode::ColorBurn).unwrap();
        let p = dir.join("blend.pivxel");
        save_project(&doc, &p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("\"blend\": \"color_burn\""));
        assert_eq!(text.matches("\"blend\"").count(), 1, "normal layers don't write the field");
        let back = open_any(&p).unwrap();
        assert_eq!(back, doc);
        assert_eq!(back.frames[0].layers[1].blend, BlendMode::ColorBurn);

        // Older projects have no blend field: they load as Normal.
        let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
        for f in old["frames"].as_array_mut().unwrap() {
            for l in f["layers"].as_array_mut().unwrap() {
                l.as_object_mut().unwrap().remove("blend");
            }
        }
        let old_doc: CanvasDocument = serde_json::from_value(old).unwrap();
        assert!(old_doc.frames[0].layers.iter().all(|l| l.blend == BlendMode::Normal));
    }

    #[test]
    fn recent_files_dedupe_and_folders() {
        let mut r = RecentFiles::default();
        r.push(Path::new("/x/a.pivxel"));
        r.push(Path::new("/x/b.pivxel"));
        r.push(Path::new("/x/a.pivxel"));
        assert_eq!(r.files.len(), 2);
        assert!(r.files[0].ends_with("a.pivxel"));
        assert_eq!(r.folders().len(), 1);
    }
}
