//! Top menu bar with drop-down menus.

use std::borrow::Cow;

use super::font::{measure_text, GLYPH_H};
use crate::mods::ModMenuEntry;
use super::pixui::{PixUi, Rect, SimpleKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    NewSprite,
    Open,
    Save,
    SaveAs,
    SaveBinary,
    Export,
    ShowHome,
    ShowAgents,
    Exit,
    Undo,
    Redo,
    ResizeCanvas,
    LoadReference,
    ClearReference,
    NewLayer,
    DuplicateLayer,
    MoveLayerUp,
    MoveLayerDown,
    DeleteLayer,
    FlipLayerH,
    FlipLayerV,
    AddFrame,
    DuplicateFrame,
    DeleteFrame,
    PlayPause,
    LoadAudio,
    FitFramesToAudio,
    ClearAudio,
    ToggleGrid,
    ZoomIn,
    ZoomOut,
    FitView,
    ToggleUiScale,
    SelectAll,
    Deselect,
    Cut,
    Copy,
    Paste,
    DeleteSelection,
    ToggleOnion,
    ToggleLayerLock,
    Preferences,
    ToolHotkeys,
    NewTilemapLayer,
    ConvertToTilemap,
    LoadPalette,
    SavePalette,
    TfCw,
    TfCcw,
    Tf180,
    TfFlipH,
    TfFlipV,
    TfDouble,
    TfHalf,
    TfCustom,
    ToggleMirrorX,
    ToggleMirrorY,
    ToggleIso,
    IsoTile8,
    IsoTile16,
    IsoTile32,
    MergeDown,
    Flatten,
    RasterizeText,
    CropToSelection,
    Autocrop,
    ReplaceColor,
    Outline,
    AutoShade,
    RemapPalette,
    ReverseFrames,
    ImportSpriteSheet,
    PixelArtSnapper,
    TiledOff,
    TiledBoth,
    TiledX,
    TiledY,
    ToggleTiledDim,
    ToggleStackPreview,
    ToggleMiniPreview,
    /// Run the mod command with this index in `ModManager::commands`.
    ModCommand(usize),
    ReloadMods,
    OpenModsFolder,
}

/// What's currently possible, so menu items can grey out.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuContext {
    pub editor: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_reference: bool,
    pub many_layers: bool,
    pub many_frames: bool,
    pub playing: bool,
    pub grid: bool,
    pub has_selection: bool,
    pub has_clipboard: bool,
    pub onion: bool,
    pub layer_locked: bool,
    pub tile_layer: bool,
    /// A pixel layer that isn't locked, so transforms can run.
    pub can_transform: bool,
    pub mirror_x: bool,
    pub mirror_y: bool,
    pub iso: bool,
    pub iso_tile_w: u32,
    /// The active layer has a pixel layer below it that can take a merge.
    pub can_merge_down: bool,
    pub text_layer: bool,
    pub can_move_layer_up: bool,
    pub can_move_layer_down: bool,
    /// The sprite has tilemap layers and the selection doesn't start on their grid.
    pub crop_off_tile_grid: bool,
    pub tiled: crate::canvas::TiledMode,
    pub tiled_dim: bool,
    pub stack_preview: bool,
    pub mini_preview: bool,
    pub has_audio: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MenuState {
    pub open: Option<usize>,
}

impl MenuState {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

struct Item {
    label: Cow<'static, str>,
    shortcut: Cow<'static, str>,
    action: MenuAction,
    enabled: bool,
    checked: Option<bool>,
    tooltip: Option<String>,
}

enum Entry {
    Item(Item),
    /// A non-clickable heading inside a menu (a mod's name).
    Label(String),
    Sep,
}

fn item(label: &'static str, shortcut: &'static str, action: MenuAction, enabled: bool) -> Entry {
    Entry::Item(Item { label: label.into(), shortcut: shortcut.into(), action, enabled, checked: None, tooltip: None })
}

fn check(label: &'static str, shortcut: &'static str, action: MenuAction, enabled: bool, on: bool) -> Entry {
    Entry::Item(Item { label: label.into(), shortcut: shortcut.into(), action, enabled, checked: Some(on), tooltip: None })
}

/// The Mods menu: each mod's name with its commands under it, then Reload and
/// Open Mods Folder.
fn mods_menu(e: bool, mods: &[ModMenuEntry]) -> Vec<Entry> {
    let mut out = Vec::new();
    for m in mods {
        match m {
            ModMenuEntry::Header(name) => out.push(Entry::Label(name.clone())),
            ModMenuEntry::Command { index, label, shortcut, tooltip } => out.push(Entry::Item(Item {
                label: format!("  {}", label).into(),
                shortcut: shortcut.clone().into(),
                action: MenuAction::ModCommand(*index),
                enabled: e,
                checked: None,
                tooltip: tooltip.clone(),
            })),
            ModMenuEntry::Broken { name, error } => out.push(Entry::Item(Item {
                label: format!("{} (failed to load)", name).into(),
                shortcut: "".into(),
                action: MenuAction::ReloadMods,
                enabled: false,
                checked: None,
                tooltip: Some(error.clone()),
            })),
        }
    }
    if mods.is_empty() {
        out.push(Entry::Label("No mods installed".to_string()));
    }
    out.push(Entry::Sep);
    out.push(item("Reload Mods", "", MenuAction::ReloadMods, true));
    out.push(item("Open Mods Folder", "", MenuAction::OpenModsFolder, true));
    out
}

fn menus(c: &MenuContext, mods: &[ModMenuEntry]) -> Vec<(&'static str, Vec<Entry>)> {
    use crate::canvas::TiledMode;
    use MenuAction::*;
    let e = c.editor;
    vec![
        (
            "File",
            vec![
                item("New Sprite...", "Ctrl+N", NewSprite, true),
                item("Open...", "Ctrl+O", Open, true),
                item("Import Sprite Sheet...", "", ImportSpriteSheet, true),
                Entry::Sep,
                item("Save", "Ctrl+S", Save, e),
                item("Save As...", "Ctrl+Shift+S", SaveAs, e),
                item("Save Binary (.pvx)...", "", SaveBinary, e),
                item("Export PNG...", "Ctrl+E", Export, e),
                Entry::Sep,
                item("Home", "", ShowHome, true),
                item("Exit", "", Exit, true),
            ],
        ),
        (
            "Edit",
            vec![
                item("Undo", "Ctrl+Z", Undo, e && c.can_undo),
                item("Redo", "Ctrl+Y", Redo, e && c.can_redo),
                Entry::Sep,
                item("Cut", "Ctrl+X", Cut, e && c.has_selection),
                item("Copy", "Ctrl+C", Copy, e),
                item("Paste", "Ctrl+V", Paste, e && c.has_clipboard),
                item("Delete", "Del", DeleteSelection, e && c.has_selection),
                Entry::Sep,
                item("Select All", "Ctrl+A", SelectAll, e),
                item("Deselect", "Ctrl+D", Deselect, e && c.has_selection),
                Entry::Sep,
                item("Preferences...", "Ctrl+,", Preferences, true),
                item("Tool Hotkeys...", "", ToolHotkeys, true),
            ],
        ),
        (
            "Sprite",
            vec![
                item("Canvas Size...", "", ResizeCanvas, e),
                Entry::Sep,
                item("Load Reference...", "", LoadReference, e),
                item("Clear Reference", "", ClearReference, e && c.has_reference),
                Entry::Sep,
                item("Load Palette...", "", LoadPalette, e),
                item("Save Palette...", "", SavePalette, e),
                Entry::Sep,
                item(
                    if c.crop_off_tile_grid { "Crop (selection off tile grid)" } else { "Crop to Selection" },
                    "",
                    CropToSelection,
                    e && c.has_selection && !c.crop_off_tile_grid,
                ),
                item("Autocrop", "", Autocrop, e),
                item("Replace Color...", "", ReplaceColor, e),
                item("Outline...", "", Outline, e && c.can_transform),
                item("Auto-Shade...", "", AutoShade, e && c.can_transform),
                item("Remap to Palette...", "", RemapPalette, e),
                item("Pixel Art Snapper...", "", PixelArtSnapper, e),
            ],
        ),
        (
            "Layer",
            vec![
                item("New Layer", "", NewLayer, e),
                item("Duplicate Layer", "", DuplicateLayer, e),
                item("Move Layer Up", "", MoveLayerUp, e && c.can_move_layer_up),
                item("Move Layer Down", "", MoveLayerDown, e && c.can_move_layer_down),
                item("Delete Layer", "", DeleteLayer, e && c.many_layers),
                check("Lock Layer", "", ToggleLayerLock, e, c.layer_locked),
                Entry::Sep,
                item("New Tilemap Layer...", "", NewTilemapLayer, e),
                item("Convert to Tilemap...", "", ConvertToTilemap, e && !c.tile_layer && !c.text_layer),
                Entry::Sep,
                item("Flip Horizontal", "", FlipLayerH, e && !c.tile_layer && !c.text_layer),
                item("Flip Vertical", "", FlipLayerV, e && !c.tile_layer && !c.text_layer),
                Entry::Sep,
                item("Merge Down", "", MergeDown, e && c.can_merge_down),
                item("Flatten", "", Flatten, e && c.many_layers),
                item("Convert Text to Pixels", "", RasterizeText, e && c.text_layer),
            ],
        ),
        (
            "Transform",
            vec![
                item("Rotate 90 CW", "", TfCw, e && c.can_transform),
                item("Rotate 90 CCW", "", TfCcw, e && c.can_transform),
                item("Rotate 180", "", Tf180, e && c.can_transform),
                item("Flip Horizontal", "", TfFlipH, e && c.can_transform),
                item("Flip Vertical", "", TfFlipV, e && c.can_transform),
                Entry::Sep,
                item("Scale 2x", "", TfDouble, e && c.can_transform),
                item("Scale 1/2", "", TfHalf, e && c.can_transform),
                item("Rotate / Scale...", "", TfCustom, e && c.can_transform),
                Entry::Sep,
                check("Mirror Left/Right", "H", ToggleMirrorX, e && !c.tile_layer, c.mirror_x),
                check("Mirror Up/Down", "J", ToggleMirrorY, e && !c.tile_layer, c.mirror_y),
            ],
        ),
        (
            "Frame",
            vec![
                item("New Frame", "", AddFrame, e),
                item("Duplicate Frame", "", DuplicateFrame, e),
                item("Delete Frame", "", DeleteFrame, e && c.many_frames),
                Entry::Sep,
                check("Play Animation", "Space", PlayPause, e, c.playing),
                Entry::Sep,
                item("Reverse Frames", "", ReverseFrames, e && c.many_frames),
                Entry::Sep,
                item("Load Audio...", "", LoadAudio, e),
                item("Fit Frames to Audio", "", FitFramesToAudio, e && c.has_audio),
                item("Clear Audio", "", ClearAudio, e && c.has_audio),
            ],
        ),
        (
            "View",
            vec![
                check("Pixel Grid", "", ToggleGrid, e, c.grid),
                check("Onion Skin", "", ToggleOnion, e, c.onion),
                check("Mini Preview", "", ToggleMiniPreview, e, c.mini_preview),
                check("2.5D Stack Preview", "", ToggleStackPreview, e, c.stack_preview),
                item("Agents Gallery", "", ShowAgents, true),
                Entry::Sep,
                check("Isometric Mode", "K", ToggleIso, e, c.iso),
                check("Iso Tile 8x4", "", IsoTile8, e, c.iso_tile_w == 8),
                check("Iso Tile 16x8", "", IsoTile16, e, c.iso_tile_w == 16),
                check("Iso Tile 32x16", "", IsoTile32, e, c.iso_tile_w == 32),
                Entry::Sep,
                item("Zoom In", "", ZoomIn, e),
                item("Zoom Out", "", ZoomOut, e),
                item("Fit to Window", "", FitView, e),
                Entry::Sep,
                item("Toggle UI Scale", "", ToggleUiScale, true),
                Entry::Sep,
                check("Tiled Mode: Off", "", TiledOff, e, c.tiled == TiledMode::Off),
                check("Tiled Mode: Both", "", TiledBoth, e, c.tiled == TiledMode::Both),
                check("Tiled Mode: X Only", "", TiledX, e, c.tiled == TiledMode::X),
                check("Tiled Mode: Y Only", "", TiledY, e, c.tiled == TiledMode::Y),
                check("Dim Tiled Copies", "", ToggleTiledDim, e && c.tiled != TiledMode::Off, c.tiled_dim),
            ],
        ),
        ("Mods", mods_menu(e, mods)),
    ]
}

const ITEM_H: i32 = 12;

/// Draw the bar (and any open menu). Call after everything else so the
/// drop-down sits on top; while a menu is open the rest of the UI should be
/// drawn with `modal_blocking = true`.
pub fn show_menu_bar(ui: &mut PixUi<'_>, rect: Rect, st: &mut MenuState, ctx: &MenuContext, mods: &[ModMenuEntry]) -> Option<MenuAction> {
    let th = ui.theme();
    let menus = menus(ctx, mods);
    ui.buf.fill_rect(rect, th.panel_face);
    ui.buf.fill_rect(Rect::new(rect.x, rect.y, rect.w, 1), th.panel_hi);
    ui.buf.fill_rect(Rect::new(rect.x, rect.bottom() - 1, rect.w, 1), th.outline);

    let mut headers = Vec::new();
    let mut x = rect.x + 3;
    for (title, _) in &menus {
        let w = measure_text(title) + 10;
        headers.push(Rect::new(x, rect.y + 1, w, rect.h - 2));
        x += w;
    }

    let mut action = None;
    let mut clicked_header = false;
    for (i, h) in headers.iter().enumerate() {
        let hov = ui.hovered(*h);
        if hov && ui.input.left_pressed {
            st.open = if st.open == Some(i) { None } else { Some(i) };
            clicked_header = true;
        } else if hov && st.open.is_some() {
            st.open = Some(i);
        }
        let open = st.open == Some(i);
        if open {
            ui.buf.fill_rect(*h, th.accent);
        } else if hov {
            ui.buf.fill_rect(*h, th.panel_hi);
        }
        let col = if open { th.text_dark } else { th.text };
        ui.buf.draw_text(h.x + 5, h.y + (h.h - GLYPH_H) / 2, menus[i].0, col);
    }

    if let Some(i) = st.open {
        let entries = &menus[i].1;
        let label_w = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Item(it) => Some(measure_text(&it.label)),
                Entry::Label(l) => Some(measure_text(l)),
                Entry::Sep => None,
            })
            .max()
            .unwrap_or(40);
        let key_w = entries
            .iter()
            .filter_map(|e| if let Entry::Item(it) = e { Some(measure_text(&it.shortcut)) } else { None })
            .max()
            .unwrap_or(0);
        let w = 14 + label_w + 16 + key_w + 8;
        let h: i32 = entries.iter().map(|e| if matches!(e, Entry::Sep) { 5 } else { ITEM_H }).sum::<i32>() + 4;
        let drop = Rect::new(headers[i].x, rect.bottom(), w, h);

        ui.buf.fill_rect(Rect::new(drop.x + 2, drop.y + 2, drop.w, drop.h), RgbaShadow::COLOR);
        ui.buf.fill_rect(drop, th.panel_face);
        ui.buf.stroke_rect(drop, th.outline);
        ui.buf.fill_rect(Rect::new(drop.x + 1, drop.y + 1, drop.w - 2, 1), th.panel_hi);

        let mut y = drop.y + 2;
        for e in entries {
            match e {
                Entry::Sep => {
                    ui.buf.fill_rect(Rect::new(drop.x + 4, y + 2, drop.w - 8, 1), th.panel_sh);
                    y += 5;
                }
                Entry::Label(text) => {
                    ui.buf.draw_text(drop.x + 6, y + (ITEM_H - GLYPH_H) / 2, text, th.text_dim);
                    y += ITEM_H;
                }
                Entry::Item(it) => {
                    let r = Rect::new(drop.x + 2, y, drop.w - 4, ITEM_H);
                    if let Some(tip) = &it.tooltip {
                        if ui.hovered(r) {
                            ui.set_tooltip(tip.clone());
                        }
                    }
                    let hov = it.enabled && ui.hovered(r);
                    if hov {
                        ui.buf.fill_rect(r, th.titlebar_bg);
                        if ui.input.left_pressed {
                            action = Some(it.action);
                        }
                    }
                    let (col, dim) = if !it.enabled {
                        (th.btn_disabled_text, th.btn_disabled_text)
                    } else {
                        (th.text, if hov { th.text } else { th.text_dim })
                    };
                    let ty = y + (ITEM_H - GLYPH_H) / 2;
                    if it.checked == Some(true) {
                        ui.buf.fill_rect(Rect::new(r.x + 3, ty + 2, 4, 4), th.accent);
                    }
                    ui.buf.draw_text(r.x + 12, ty, &it.label, col);
                    if !it.shortcut.is_empty() {
                        ui.buf.draw_text(r.right() - 4 - measure_text(&it.shortcut), ty, &it.shortcut, dim);
                    }
                    y += ITEM_H;
                }
            }
        }

        let close = action.is_some()
            || ui.input.key_pressed(SimpleKey::Escape)
            || (ui.input.left_pressed && !clicked_header && !drop.contains(ui.input.mouse_x, ui.input.mouse_y));
        if close {
            st.open = None;
        }
    }
    action
}

struct RgbaShadow;
impl RgbaShadow {
    const COLOR: crate::canvas::RgbaColor = crate::canvas::RgbaColor::new(10, 8, 14, 150);
}
