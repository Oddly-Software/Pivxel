//! Edit → Preferences: app-wide settings, saved between launches.

use crate::prefs::{Checkerboard, GridStrength, OnionColors, Preferences, ThemeKind};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;

#[derive(Clone, Debug, Default)]
pub struct PreferencesModalState {
    pub open: bool,
    /// Edited copy; only applied on Save.
    pub draft: Preferences,
    pub port_input: String,
    pub status: Option<Result<String, String>>,
    /// Warning popup shown before enabling `unlimited_audio_frames`.
    pub confirm_unlimited: bool,
}

impl PreferencesModalState {
    pub fn open_with(&mut self, current: &Preferences) {
        self.draft = current.clone();
        self.port_input = current.mcp_port.to_string();
        self.status = None;
        self.confirm_unlimited = false;
        self.open = true;
    }
}

const ROW_H: i32 = 15;
const ROW_STEP: i32 = 18;
const LABEL_W: i32 = 82;

fn section(ui: &mut PixUi<'_>, x: i32, y: i32, w: i32, title: &str) {
    let th = ui.theme();
    ui.buf.draw_text(x, y, title, th.accent);
    let lx = x + measure_text(title) + 4;
    for px in (lx..x + w).step_by(2) {
        ui.buf.put_pixel(px, y + GLYPH_H / 2, th.text_dim);
    }
}

/// A labelled row of mutually exclusive buttons. Returns the clicked index.
fn choice_row(ui: &mut PixUi<'_>, x: i32, y: i32, label: &str, options: &[(&str, &str)], selected: usize) -> Option<usize> {
    let th = ui.theme();
    ui.buf.draw_text(x + 4, y + (ROW_H - GLYPH_H) / 2, label, th.text);
    let mut bx = x + LABEL_W;
    let mut clicked = None;
    for (i, (text, tip)) in options.iter().enumerate() {
        let w = measure_text(text) + 10;
        let tip = if tip.is_empty() { None } else { Some(*tip) };
        if ui.button(Rect::new(bx, y, w, ROW_H), text, None, i == selected, true, tip) {
            clicked = Some(i);
        }
        bx += w + 3;
    }
    clicked
}

fn setup_command(port: u16) -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string().replace('\\', "/"))
        .unwrap_or_else(|_| "C:/path/to/pivxel.exe".into());
    let mut cmd = format!("claude mcp add --scope user pivxel -- \"{}\" --mcp-bridge", exe);
    if port != crate::mcp::DEFAULT_MCP_PORT {
        cmd.push_str(&format!(" --mcp-port {}", port));
    }
    cmd
}

/// Draw the dialog. Returns the new preferences when the user presses Save.
pub fn show_preferences_modal(ui: &mut PixUi<'_>, modal: &mut PreferencesModalState) -> Option<Preferences> {
    if !modal.open {
        return None;
    }
    ui.modal_blocking = modal.confirm_unlimited;
    ui.draw_dim_overlay();

    let fb_w = ui.buf.width as i32;
    let fb_h = ui.buf.height as i32;
    let mw = 336;
    let mh = 16 + 6 + 5 * (GLYPH_H + 9) + 12 * ROW_STEP + 14 + 26;
    let win = Rect::new((fb_w - mw) / 2, ((fb_h - mh) / 2).max(2), mw, mh);
    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "PREFERENCES");
    let close = Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14);
    if ui.button(close, "", Some(IconKind::Close), false, true, Some("Close")) {
        *ui.focused_input = None;
        modal.open = false;
        return None;
    }
    let left = win.x + 8;
    let inner_w = win.w - 16;
    let d = &mut modal.draft;
    let mut y = title_r.bottom() + 6;

    // ---- Display ----
    section(ui, left, y, inner_w, "Display");
    y += GLYPH_H + 5;
    let scales = [("1x", ""), ("2x", ""), ("3x", "Bigger UI, fits large screens"), ("4x", "Biggest UI")];
    if let Some(i) = choice_row(ui, left, y, "UI scale", &scales, (d.ui_scale.clamp(1, 4) - 1) as usize) {
        d.ui_scale = i as u32 + 1;
    }
    y += ROW_STEP;
    let theme_opts: Vec<(&str, &str)> = ThemeKind::ALL.iter().map(|t| (t.label(), "")).collect();
    let cur = ThemeKind::ALL.iter().position(|t| *t == d.theme).unwrap_or(0);
    if let Some(i) = choice_row(ui, left, y, "Theme", &theme_opts, cur) {
        d.theme = ThemeKind::ALL[i];
    }
    y += ROW_STEP;
    let grids = [GridStrength::Faint, GridStrength::Normal, GridStrength::Strong];
    let cur = grids.iter().position(|g| *g == d.grid).unwrap_or(1);
    if let Some(i) = choice_row(ui, left, y, "Pixel grid", &[("Faint", ""), ("Normal", ""), ("Strong", "")], cur) {
        d.grid = grids[i];
    }
    y += ROW_STEP;
    let checks = [Checkerboard::Light, Checkerboard::Dark, Checkerboard::HighContrast];
    let cur = checks.iter().position(|c| *c == d.checkerboard).unwrap_or(0);
    if let Some(i) = choice_row(ui, left, y, "Transparency", &[("Light", ""), ("Dark", ""), ("Contrast", "Easiest to see")], cur) {
        d.checkerboard = checks[i];
    }
    y += ROW_STEP + 4;

    // ---- Accessibility ----
    section(ui, left, y, inner_w, "Accessibility");
    y += GLYPH_H + 5;
    let onions = [OnionColors::RedBlue, OnionColors::OrangeTeal, OnionColors::MagentaGreen];
    let cur = onions.iter().position(|o| *o == d.onion).unwrap_or(0);
    let opts = [
        ("Red/Blue", "Previous frame red, next blue"),
        ("Orange/Teal", "Easier to tell apart with color blindness"),
        ("Pink/Green", "Previous frame pink, next green"),
    ];
    if let Some(i) = choice_row(ui, left, y, "Onion skin", &opts, cur) {
        d.onion = onions[i];
    }
    y += ROW_STEP + 4;

    // ---- New sprites ----
    section(ui, left, y, inner_w, "New Sprites");
    y += GLYPH_H + 5;
    let sizes = [16u32, 32, 64, 128];
    let cur = sizes.iter().position(|s| *s == d.new_sprite_size).unwrap_or(usize::MAX);
    if let Some(i) = choice_row(ui, left, y, "Size", &[("16", ""), ("32", ""), ("64", ""), ("128", "")], cur) {
        d.new_sprite_size = sizes[i];
    }
    y += ROW_STEP;
    ui.buf.draw_text(left + 4, y + (ROW_H - GLYPH_H) / 2, "FPS", ui.theme().text);
    let bx = left + LABEL_W;
    if ui.button(Rect::new(bx, y, 15, ROW_H), "-", None, false, d.default_fps > 1, None) {
        d.default_fps -= 1;
    }
    let fps = d.default_fps.to_string();
    ui.buf.draw_text(bx + 19 + (14 - measure_text(&fps)) / 2, y + (ROW_H - GLYPH_H) / 2, &fps, ui.theme().text);
    if ui.button(Rect::new(bx + 37, y, 15, ROW_H), "+", None, false, d.default_fps < 24, None) {
        d.default_fps += 1;
    }
    y += ROW_STEP + 4;

    // ---- MCP ----
    section(ui, left, y, inner_w, "Claude / MCP");
    y += GLYPH_H + 5;
    ui.checkbox(Rect::new(left + 4, y, inner_w - 4, ROW_H), &mut d.mcp_enabled, "MCP server (restart Pivxel to apply)");
    y += ROW_STEP;
    ui.buf.draw_text(left + 4, y + (ROW_H - GLYPH_H) / 2, "Port", ui.theme().text);
    ui.text_input("pref_port", Rect::new(left + LABEL_W, y, 46, ROW_H), &mut modal.port_input, "3847", 5);
    y += ROW_STEP;
    let port_now = modal.port_input.trim().parse::<u16>().ok().filter(|p| *p > 0);
    if ui.button(Rect::new(left + 4, y, 150, ROW_H), "Copy Claude Code setup", None, false, true, Some("Copies the 'claude mcp add' command for this Pivxel")) {
        let cmd = setup_command(port_now.unwrap_or(crate::mcp::DEFAULT_MCP_PORT));
        modal.status = Some(
            arboard::Clipboard::new()
                .and_then(|mut c| c.set_text(cmd))
                .map(|_| "Copied. Paste it in a terminal.".to_string())
                .map_err(|e| format!("Could not copy: {}", e)),
        );
    }
    y += ROW_STEP + 4;

    // ---- General ----
    let d = &mut modal.draft;
    section(ui, left, y, inner_w, "General");
    y += GLYPH_H + 5;
    let mins = [0u32, 1, 5, 10];
    let cur = mins.iter().position(|m| *m == d.autosave_minutes).unwrap_or(0);
    let tip = "Saves sprites that already have a .pivxel file";
    if let Some(i) = choice_row(ui, left, y, "Autosave", &[("Off", tip), ("1 min", tip), ("5 min", tip), ("10 min", tip)], cur) {
        d.autosave_minutes = mins[i];
    }
    y += ROW_STEP;
    let mut unlim_ui = d.unlimited_audio_frames;
    if ui.checkbox(
        Rect::new(left + 4, y, inner_w - 4, ROW_H),
        &mut unlim_ui,
        "No frame cap for Fit Frames to Audio",
    ) {
        if unlim_ui && !d.unlimited_audio_frames {
            modal.confirm_unlimited = true;
        } else {
            d.unlimited_audio_frames = false;
        }
    }
    y += ROW_STEP + 2;

    if let Some(s) = &modal.status {
        let th = ui.theme();
        let (text, col) = match s {
            Ok(t) => (t.as_str(), th.status_ok),
            Err(e) => (e.as_str(), th.status_err),
        };
        ui.buf.draw_text(left, y, text, col);
    }

    // ---- Buttons ----
    let btn_y = win.bottom() - 22;
    let bw = 60;
    let save = ui.button(Rect::new(win.right() - 8 - bw * 2 - 6, btn_y, bw, 16), "Save", None, true, true, None)
        || (ui.input.key_pressed(SimpleKey::Enter) && ui.focused_input.map_or(true, |f| f.starts_with("pref_")));
    let cancel = ui.button(Rect::new(win.right() - 8 - bw, btn_y, bw, 16), "Cancel", None, false, true, None);

    // Warning confirmation window when enabling unlimited audio frames.
    if modal.confirm_unlimited {
        ui.modal_blocking = false;
        ui.draw_dim_overlay();
        let ww = 256;
        let wh = 96;
        let wrect = Rect::new((fb_w - ww) / 2, (fb_h - wh) / 2, ww, wh);
        ui.panel(wrect);
        let wt = Rect::new(wrect.x + 2, wrect.y + 2, wrect.w - 4, 16);
        ui.titlebar(wt, "WARNING");
        let th = ui.theme();
        let wx = wrect.x + 10;
        let mut wy = wt.bottom() + 8;
        ui.buf.draw_text(wx, wy, "Disable the 1,000-frame audio cap?", th.status_warn);
        wy += GLYPH_H + 5;
        ui.buf.draw_text(wx, wy, "Long audio tracks can create thousands", th.text);
        wy += GLYPH_H + 3;
        ui.buf.draw_text(wx, wy, "of frames and use a lot of RAM.", th.text);
        let wby = wrect.bottom() - 22;
        if ui.button(Rect::new(wx, wby, 96, 16), "Enable Anyway", None, true, true, None) {
            modal.draft.unlimited_audio_frames = true;
            modal.confirm_unlimited = false;
        }
        if ui.button(Rect::new(wx + 102, wby, 60, 16), "Cancel", None, false, true, None)
            || ui.input.key_pressed(SimpleKey::Escape)
        {
            modal.confirm_unlimited = false;
        }
        return None;
    }

    if cancel {
        *ui.focused_input = None;
        modal.open = false;
        return None;
    }
    if !save {
        return None;
    }
    let Some(port) = port_now else {
        modal.status = Some(Err("Port must be a number from 1 to 65535".into()));
        return None;
    };
    modal.draft.mcp_port = port;
    modal.draft.sanitize();
    *ui.focused_input = None;
    modal.open = false;
    Some(modal.draft.clone())
}
