//! Tab strip (Home + the open sprite) and the Home start page.

use std::path::{Path, PathBuf};

use crate::canvas::RgbaColor;
use crate::project::RecentFiles;

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;
use super::McpStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Home,
    Editor,
    Agents,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabAction {
    ShowHome,
    ShowAgents,
    CloseHome,
    ShowEditor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeAction {
    NewSprite,
    Open,
    OpenRecent(PathBuf),
    OpenInFolder(PathBuf),
    ForgetRecent(PathBuf),
}

fn tab(ui: &mut PixUi<'_>, r: Rect, label: &str, icon: Option<IconKind>, active: bool, closable: bool) -> (bool, bool) {
    let th = ui.theme();
    let hov = ui.hovered(r);
    let face = if active { th.panel_face } else if hov { th.panel_hi } else { th.panel_sh };
    ui.buf.fill_rect(r, face);
    ui.buf.fill_rect(Rect::new(r.x, r.y, 1, r.h), th.outline);
    ui.buf.fill_rect(Rect::new(r.right() - 1, r.y, 1, r.h), th.outline);
    ui.buf.fill_rect(Rect::new(r.x, r.y, r.w, 1), th.outline);
    if active {
        ui.buf.fill_rect(Rect::new(r.x + 1, r.y + 1, r.w - 2, 1), th.accent);
    }
    let mut x = r.x + 5;
    let ty = r.y + (r.h - GLYPH_H) / 2 + 1;
    if let Some(ic) = icon {
        ui.buf.draw_icon(x, r.y + (r.h - 9) / 2 + 1, ic, th.text, th.accent);
        x += 12;
    }
    ui.buf.draw_text(x, ty, label, if active { th.text } else { th.text_dim });

    let mut close_clicked = false;
    if closable {
        let cr = Rect::new(r.right() - 12, r.y + (r.h - 9) / 2 + 1, 9, 9);
        let ch = ui.hovered(cr);
        if ch {
            ui.buf.fill_rect(cr, th.titlebar_bg);
        }
        ui.buf.draw_text(cr.x + 2, cr.y + 1, "x", if ch { th.text } else { th.text_dim });
        close_clicked = ch && ui.input.left_pressed;
    }
    let clicked = hov && ui.input.left_pressed && !close_clicked;
    (clicked, close_clicked)
}

pub fn show_tab_bar(
    ui: &mut PixUi<'_>,
    rect: Rect,
    view: View,
    home_tab: bool,
    sprite_label: &str,
    agents_tab: Option<usize>,
) -> Option<TabAction> {
    let th = ui.theme();
    ui.buf.fill_rect(rect, th.workspace_bg);
    ui.buf.fill_rect(Rect::new(rect.x, rect.bottom() - 1, rect.w, 1), th.outline);
    let mut x = rect.x + 3;
    let mut out = None;
    if home_tab {
        let w = measure_text("Home") + 32;
        let (c, close) = tab(ui, Rect::new(x, rect.y + 1, w, rect.h - 1), "Home", Some(IconKind::Home), view == View::Home, true);
        if close {
            out = Some(TabAction::CloseHome);
        } else if c {
            out = Some(TabAction::ShowHome);
        }
        x += w + 2;
    }
    let w = measure_text(sprite_label) + 14;
    let (c, _) = tab(ui, Rect::new(x, rect.y + 1, w, rect.h - 1), sprite_label, None, view == View::Editor, false);
    if c {
        out = Some(TabAction::ShowEditor);
    }
    x += w + 2;
    if let Some(n) = agents_tab {
        let label = format!("Agents ({})", n);
        let w = measure_text(&label) + 14;
        let (c, _) = tab(ui, Rect::new(x, rect.y + 1, w, rect.h - 1), &label, None, view == View::Agents, false);
        if c {
            out = Some(TabAction::ShowAgents);
        }
    }
    out
}

pub struct HomeContext<'a> {
    pub recent: &'a RecentFiles,
    pub mcp_status: &'a McpStatus,
    pub message: Option<&'a Result<String, String>>,
}

fn big_text(ui: &mut PixUi<'_>, x: i32, y: i32, s: &str, scale: i32, c: RgbaColor) {
    super::font::draw_text_into(0, 0, s, c, |gx, gy, col| {
        ui.buf.fill_rect(Rect::new(x + gx * scale, y + gy * scale, scale, scale), col)
    });
}

fn link(ui: &mut PixUi<'_>, x: i32, y: i32, label: &str, icon: IconKind) -> bool {
    let th = ui.theme();
    let r = Rect::new(x - 2, y - 2, measure_text(label) + 18, GLYPH_H + 5);
    let hov = ui.hovered(r);
    if hov {
        ui.buf.fill_rect(r, th.panel_hi);
    }
    ui.buf.draw_icon(x, y - 1, icon, th.text, th.accent);
    ui.buf.draw_text(x + 13, y, label, if hov { th.accent } else { th.text });
    hov && ui.input.left_pressed
}

fn titled_box(ui: &mut PixUi<'_>, r: Rect, title: &str) -> Rect {
    let accent = ui.theme().accent;
    ui.draw_text_shadow(r.x + 1, r.y, title, accent);
    let body = Rect::new(r.x, r.y + GLYPH_H + 4, r.w, r.h - GLYPH_H - 4);
    ui.sunken(body);
    body.inset(3)
}

fn shorten(path: &Path, max_w: i32) -> String {
    let s = path.display().to_string();
    if measure_text(&s) <= max_w {
        return s;
    }
    let chars: Vec<char> = s.chars().collect();
    let keep = ((max_w / 6) - 3).max(4) as usize;
    let tail: String = chars[chars.len().saturating_sub(keep)..].iter().collect();
    format!("...{}", tail)
}

/// A clickable list row: bold name then dim detail. Right-click forgets it.
fn path_row(ui: &mut PixUi<'_>, r: Rect, name: &str, detail: &str, exists: bool) -> (bool, bool) {
    let th = ui.theme();
    let hov = ui.hovered(r);
    if hov {
        ui.buf.fill_rect(r, th.titlebar_bg);
    }
    let ty = r.y + (r.h - GLYPH_H) / 2;
    let name_col = if !exists { th.text_dim } else if hov { th.accent } else { th.text };
    ui.buf.draw_text(r.x + 3, ty, name, name_col);
    let dx = r.x + 3 + measure_text(name) + 8;
    let prev = ui.buf.clip_rect();
    ui.buf.set_clip(r.intersect(prev));
    ui.buf.draw_text(dx, ty, detail, th.text_dim);
    ui.buf.set_clip(prev);
    (hov && ui.input.left_pressed, hov && ui.input.right_pressed)
}

pub fn show_home(ui: &mut PixUi<'_>, rect: Rect, ctx: &HomeContext<'_>) -> Option<HomeAction> {
    let th = ui.theme();
    ui.buf.fill_rect(rect, th.workspace_bg);
    let mut out = None;
    let pad = 8;
    let inner = rect.inset(pad);

    // Header: logo, name, actions.
    let logo = Rect::new(inner.x, inner.y, 34, 34);
    draw_logo(ui, logo);
    big_text(ui, logo.right() + 8, inner.y + 2, "PIVXEL", 2, th.text);
    ui.buf.draw_text(logo.right() + 9, inner.y + 20, "pixel-art studio", th.text_dim);

    let ax = logo.right() + 110;
    if link(ui, ax, inner.y + 3, "New Sprite...", IconKind::NewCanvas) {
        out = Some(HomeAction::NewSprite);
    }
    if link(ui, ax, inner.y + 16, "Open File...", IconKind::Open) {
        out = Some(HomeAction::Open);
    }
    if let Some(msg) = ctx.message {
        let (t, c) = match msg {
            Ok(m) => (m.as_str(), th.status_ok),
            Err(e) => (e.as_str(), th.status_err),
        };
        ui.buf.draw_text(ax + 110, inner.y + 10, t, c);
    }

    let top = inner.y + 44;
    let avail_h = inner.bottom() - top;
    let gap = 8;
    let left_w = (inner.w * 3 / 5).max(120);
    let right = Rect::new(inner.x + left_w + gap, top, inner.w - left_w - gap, avail_h);
    let files_h = avail_h * 3 / 5;
    let files_box = Rect::new(inner.x, top, left_w, files_h);
    let folders_box = Rect::new(inner.x, top + files_h + gap, left_w, avail_h - files_h - gap);

    // Recent files
    let body = titled_box(ui, files_box, "Recent files");
    if ctx.recent.files.is_empty() {
        ui.buf.draw_text(body.x + 3, body.y + 3, "Nothing yet - saved and opened sprites show up here.", th.text_dim);
    }
    let row_h = GLYPH_H + 5;
    for (i, f) in ctx.recent.files.iter().enumerate() {
        let r = Rect::new(body.x, body.y + i as i32 * row_h, body.w, row_h);
        if r.bottom() > body.bottom() {
            break;
        }
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let detail = f.parent().map(|p| shorten(p, body.w - measure_text(&name) - 20)).unwrap_or_default();
        let exists = f.exists();
        let (open, forget) = path_row(ui, r, &name, &detail, exists);
        if open {
            out = Some(HomeAction::OpenRecent(f.clone()));
        } else if forget {
            out = Some(HomeAction::ForgetRecent(f.clone()));
        }
        if ui.hovered(r) {
            ui.set_tooltip(if exists { "Click: open\nRight-click: remove from list" } else { "File not found\nRight-click: remove from list" });
        }
    }

    // Recent folders
    let body = titled_box(ui, folders_box, "Recent folders");
    let folders = ctx.recent.folders();
    if folders.is_empty() {
        ui.buf.draw_text(body.x + 3, body.y + 3, "-", th.text_dim);
    }
    for (i, d) in folders.iter().enumerate() {
        let r = Rect::new(body.x, body.y + i as i32 * row_h, body.w, row_h);
        if r.bottom() > body.bottom() {
            break;
        }
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.display().to_string());
        let detail = d.parent().map(|p| shorten(p, body.w - measure_text(&name) - 20)).unwrap_or_default();
        let (open, _) = path_row(ui, r, &name, &detail, d.exists());
        if open {
            out = Some(HomeAction::OpenInFolder(d.clone()));
        }
    }

    // Right column: Claude / MCP + shortcuts
    let body = titled_box(ui, right, "Claude & MCP");
    let mut y = body.y + 3;
    let x = body.x + 3;
    let (status, col) = match ctx.mcp_status {
        McpStatus::Listening(p) => (format!("Listening on 127.0.0.1:{}", p), th.status_ok),
        McpStatus::Off => ("MCP server off".to_string(), th.status_warn),
        McpStatus::Unavailable(e) => (format!("Unavailable: {}", e), th.status_err),
    };
    ui.buf.fill_rect(Rect::new(x, y + 1, 5, 5), col);
    ui.buf.draw_text(x + 9, y, &status, col);
    y += 13;
    let lines = [
        ("Claude can see the canvas with", th.text_dim),
        ("'preview' and check it with 'lint'.", th.text_dim),
        ("", th.text_dim),
        ("Connect Claude Code:", th.text),
        ("claude mcp add pivxel --", th.accent),
        ("  pivxel.exe --mcp-bridge", th.accent),
        ("", th.text_dim),
        ("Shortcuts", th.text),
        ("B pencil   E eraser", th.text_dim),
        ("I picker   G fill", th.text_dim),
        ("Ctrl+N new   Ctrl+O open", th.text_dim),
        ("Ctrl+S save  Ctrl+E export", th.text_dim),
        ("Ctrl+Z/Y undo/redo", th.text_dim),
        ("Space play / hold to pan", th.text_dim),
    ];
    let prev = ui.buf.clip_rect();
    ui.buf.set_clip(body.intersect(prev));
    for (t, c) in lines {
        if y + GLYPH_H > body.bottom() {
            break;
        }
        ui.buf.draw_text(x, y, t, c);
        y += GLYPH_H + 3;
    }
    ui.buf.set_clip(prev);
    out
}

/// Pivxel's mark: a pixel "P" on a rounded tile, drawn so it needs no asset.
fn draw_logo(ui: &mut PixUi<'_>, r: Rect) {
    let th = ui.theme();
    let tile = th.titlebar_bg;
    ui.buf.fill_rect(Rect::new(r.x + 2, r.y, r.w - 4, r.h), tile);
    ui.buf.fill_rect(Rect::new(r.x, r.y + 2, r.w, r.h - 4), tile);
    ui.buf.fill_rect(Rect::new(r.x + 2, r.bottom() - 2, r.w - 4, 2), th.outline);
    const P: [&str; 7] = ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."];
    let s = 3;
    let ox = r.x + (r.w - 5 * s) / 2;
    let oy = r.y + (r.h - 7 * s) / 2 - 1;
    for (yy, row) in P.iter().enumerate() {
        for (xx, ch) in row.chars().enumerate() {
            if ch == '#' {
                ui.buf.fill_rect(Rect::new(ox + xx as i32 * s, oy + yy as i32 * s, s, s), th.text);
            }
        }
    }
    ui.buf.fill_rect(Rect::new(ox + 4 * s, oy + 6 * s, s, s), th.accent);
}
