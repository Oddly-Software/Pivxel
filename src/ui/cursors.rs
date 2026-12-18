//! Pivxel's own mouse cursors, drawn in Pivxel (assets/cursors/cursors.pivxel)
//! and embedded as a 16x16 sprite sheet.

use crate::canvas::ToolKind;

const SHEET_PNG: &[u8] = include_bytes!("../../assets/cursors/cursors.png");
pub const CURSOR_SIZE: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CursorKind {
    Arrow,
    Pencil,
    Eraser,
    Eyedropper,
    Bucket,
    Hand,
}

impl CursorKind {
    pub const ALL: [CursorKind; 6] = [
        CursorKind::Arrow,
        CursorKind::Pencil,
        CursorKind::Eraser,
        CursorKind::Eyedropper,
        CursorKind::Bucket,
        CursorKind::Hand,
    ];

    pub fn for_tool(tool: ToolKind) -> Self {
        match tool {
            ToolKind::Pencil => CursorKind::Pencil,
            ToolKind::Eraser => CursorKind::Eraser,
            ToolKind::Eyedropper => CursorKind::Eyedropper,
            ToolKind::BucketFill => CursorKind::Bucket,
            ToolKind::Line | ToolKind::Rect | ToolKind::Ellipse => CursorKind::Pencil,
            ToolKind::Select => CursorKind::Arrow,
            ToolKind::Move => CursorKind::Hand,
            ToolKind::Shade => CursorKind::Pencil,
            ToolKind::MagicWand | ToolKind::Lasso => CursorKind::Arrow,
            ToolKind::Gradient => CursorKind::Pencil,
            ToolKind::Text => CursorKind::Arrow,
        }
    }

    fn index(self) -> u32 {
        CursorKind::ALL.iter().position(|k| *k == self).unwrap_or(0) as u32
    }

    /// Click point in sprite pixels.
    pub fn hotspot(self) -> (u32, u32) {
        match self {
            CursorKind::Arrow => (0, 0),
            CursorKind::Pencil => (0, 15),
            CursorKind::Eraser => (2, 13),
            CursorKind::Eyedropper => (0, 14),
            CursorKind::Bucket => (2, 13),
            CursorKind::Hand => (8, 8),
        }
    }
}

/// RGBA pixels of one cursor scaled by `scale`, plus its hotspot in output pixels.
pub fn cursor_rgba(kind: CursorKind, scale: u32) -> Option<(Vec<u8>, u32, u32, (u32, u32))> {
    let sheet = image::load_from_memory(SHEET_PNG).ok()?.to_rgba8();
    let scale = scale.clamp(1, 8);
    let x0 = kind.index() * CURSOR_SIZE;
    if x0 + CURSOR_SIZE > sheet.width() || CURSOR_SIZE > sheet.height() {
        return None;
    }
    let side = CURSOR_SIZE * scale;
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            out.extend_from_slice(&sheet.get_pixel(x0 + x / scale, y / scale).0);
        }
    }
    let (hx, hy) = kind.hotspot();
    let hot = (hx * scale + scale / 2, hy * scale + scale / 2);
    Some((out, side, side, hot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cursor_loads_with_an_opaque_hotspot() {
        for kind in CursorKind::ALL {
            let (rgba, w, h, (hx, hy)) = cursor_rgba(kind, 2).expect("cursor decodes");
            assert_eq!((w, h), (32, 32));
            assert_eq!(rgba.len(), 32 * 32 * 4);
            // The click point should sit on a drawn pixel.
            let a = rgba[((hy * w + hx) * 4 + 3) as usize];
            assert!(a > 0, "{:?} hotspot lands on a transparent pixel", kind);
        }
    }
}
