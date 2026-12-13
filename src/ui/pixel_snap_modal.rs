//! File > Pixel Art Snapper... dialog.

use std::path::{Path, PathBuf};

use crate::pixel_snap::{build_document, SnapImage};
use crate::project;

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

#[derive(Clone, Debug, Default)]
pub struct PixelSnapModalState {
    pub open: bool,
    pub path: Option<PathBuf>,
    image: Option<SnapImage>,
    pub width_input: String,
    pub height_input: String,
    pub colors_input: String,
    pub preserve_aspect: bool,
    pub status: Option<Result<String, String>>,
}

impl PixelSnapModalState {
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let image = SnapImage::load(path)?;
        let w = image.width.min(64).max(1);
        let h = ((image.height as f32 * w as f32 / image.width as f32).round() as u32).clamp(1, 512);
        self.width_input = w.to_string();
        self.height_input = h.to_string();
        self.colors_input = "16".into();
        self.preserve_aspect = true;
        self.status = None;
        self.path = Some(path.to_path_buf());
        self.image = Some(image);
        self.open = true;
        Ok(())
    }

    pub fn owns_input(id: &str) -> bool { id.starts_with("snap_") }

    fn values(&self) -> Result<(u32, u32, usize), String> {
        let w = self.width_input.trim().parse::<u32>().ok().filter(|v| (1..=512).contains(v)).ok_or("Width must be 1–512")?;
        let h = self.height_input.trim().parse::<u32>().ok().filter(|v| (1..=512).contains(v)).ok_or("Height must be 1–512")?;
        let colors = self.colors_input.trim().parse::<usize>().ok().filter(|v| (2..=64).contains(v)).ok_or("Palette must be 2–64 colors")?;
        Ok((w, h, colors))
    }
}

pub fn show_pixel_snap_modal(ui: &mut PixUi<'_>, modal: &mut PixelSnapModalState) -> Option<(crate::canvas::CanvasDocument, String)> {
    if !modal.open { return None; }
    ui.draw_dim_overlay();
    let mw = 264;
    let mh = 160;
    let win = Rect::new((ui.buf.width as i32 - mw) / 2, (ui.buf.height as i32 - mh) / 2, mw, mh);
    ui.panel(win);
    let title = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title, "PIXEL ART SNAPPER");
    let mut close = ui.button(Rect::new(title.right() - 15, title.y + 1, 14, 14), "", Some(IconKind::Close), false, true, Some("Close"));
    let left = win.x + 8;
    let th = ui.theme();
    let name = project::display_name(modal.path.as_deref());
    let (iw, ih) = modal.image.as_ref().map_or((0, 0), |i| (i.width, i.height));
    let mut y = title.bottom() + 6;
    ui.buf.draw_text(left, y, &format!("{}  {}x{} source", name, iw, ih), th.text_dim);
    y += GLYPH_H + 7;
    ui.buf.draw_text(left, y + 3, "Target:", th.text);
    ui.text_input("snap_w", Rect::new(left + 48, y, 43, 15), &mut modal.width_input, "width", 5);
    ui.buf.draw_text(left + 96, y + 3, "x", th.text_dim);
    ui.text_input("snap_h", Rect::new(left + 108, y, 43, 15), &mut modal.height_input, "height", 5);
    ui.buf.draw_text(left + 158, y + 3, "pixels", th.text_dim);
    y += 20;
    ui.buf.draw_text(left, y + 3, "Palette:", th.text);
    ui.text_input("snap_colors", Rect::new(left + 48, y, 43, 15), &mut modal.colors_input, "colors", 4);
    ui.buf.draw_text(left + 96, y + 3, "colors (2–64)", th.text_dim);
    y += 20;
    ui.checkbox(Rect::new(left, y, win.w - 16, 14), &mut modal.preserve_aspect, "Keep source aspect ratio");
    if ui.hovered(Rect::new(left, y, win.w - 16, 14)) { ui.set_tooltip("Changing width updates height when this is enabled."); }
    y += 20;
    ui.buf.draw_text(left, y, "Area-average + nearest palette remap", th.text_dim);
    y += GLYPH_H + 5;
    let values = modal.values();
    if let Err(e) = &values { ui.buf.draw_text(left, y, e, th.status_warn); }
    if let Some(status) = &modal.status {
        if let Err(e) = status { ui.buf.draw_text(left, y, e, th.status_err); }
    }
    let btn_y = win.bottom() - 22;
    let snap_w = measure_text("Snap to Pixels") + 16;
    let cancel_w = measure_text("Cancel") + 16;
    let enter = ui.input.key_pressed(SimpleKey::Enter) && ui.focused_input.map_or(true, PixelSnapModalState::owns_input);
    let can_snap = values.is_ok() && modal.image.is_some();
    if ui.button(Rect::new(left, btn_y, snap_w, 16), "Snap to Pixels", None, true, can_snap, Some("Create a new crisp sprite (Enter)")) || (enter && can_snap) {
        let (w, h, colors) = values.expect("validated above");
        if let Some(image) = modal.image.as_ref() {
            match build_document(image, w, h, colors) {
                Ok(doc) => {
                let msg = format!("Snapped {} to {}x{} with a {}-color palette", name, w, h, doc.palette.colors.len());
                modal.open = false;
                modal.image = None;
                modal.status = None;
                close = true;
                return Some((doc, msg));
            }
                Err(e) => modal.status = Some(Err(e)),
            }
        }
    }
    if ui.button(Rect::new(left + snap_w + 6, btn_y, cancel_w, 16), "Cancel", None, false, true, None) { close = true; }
    if close {
        if ui.focused_input.is_some_and(PixelSnapModalState::owns_input) { *ui.focused_input = None; }
        modal.open = false;
        modal.image = None;
    }
    None
}
