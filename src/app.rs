use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CustomCursor, Icon, Window, WindowId};
use crate::ui::cursors::{cursor_rgba, CursorKind};

use crate::canvas::icon::window_icon_rgba;
use crate::canvas::{CanvasDocument, RgbaColor, SharedStudioState, ToolController, ToolKind};
use crate::project::{self, RecentFiles};
use crate::ui::color_wheel::{color_panel_height, show_color_panel, ColorWheelState};
use crate::ui::home::{show_home, show_tab_bar, HomeAction, HomeContext, TabAction, View};
use crate::ui::layout::*;
use crate::ui::menu_bar::{show_menu_bar, MenuAction, MenuContext, MenuState};
use crate::ui::new_sprite::{show_new_sprite_modal, NewSpriteOutcome};
use crate::mcp::{DocRegistry, McpHttpServerHandle};
use crate::ui::agents::{show_agents, AgentAction, AgentGalleryState};
use crate::ui::canvas_view::{show_canvas_view, CanvasCache};
use crate::ui::export_modal::show_export_modal;
use crate::ui::pixel_snap_modal::PixelSnapModalState;
use crate::ui::stack_preview::{show_stack_preview, StackPreviewState};
use crate::ui::mini_preview::{show_mini_preview, MiniPreviewState};
use crate::ui::effects_modal::{
    show_outline_modal, show_remap_palette_modal, show_shade_modal, OutlineModalState,
    RemapPaletteModalState, ShadeModalState,
};
use crate::ui::hotkeys_modal::{show_hotkeys_modal, HotkeysModalState};
use crate::ui::layers_panel::show_layers_panel;
use crate::ui::palette_panel::show_palette_panel;
use crate::ui::pixui::{InputState, PixUi, PixelBuffer, Rect, SimpleKey, TextEditState};
use crate::ui::renderer::{PresentOutcome, WgpuBlitter};
use crate::ui::skin::SkinAtlas;
use crate::ui::status_bar::show_status_bar;
use crate::ui::timeline_panel::{advance_playback, show_timeline_panel};
use crate::ui::toolbar::show_toolbar;
use crate::ui::{
    CanvasViewportState, ExportModalState, ExportMode, McpStatus, NewCanvasModalState,
    PlaybackState,
};

#[derive(Debug, Clone, Copy)]
pub enum PivxelEvent {
    Repaint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UiConvergenceSnapshot {
    revision: u64,
    active_frame: usize,
    active_layer: usize,
    dims: (u32, u32),
    fps: u32,
    palette_len: usize,
    primary_color: RgbaColor,
    active_tool: ToolKind,
    ui_scale: u32,
    viewport_zoom_bits: u32,
    viewport_pan_bits: (u32, u32),
    viewport_show_grid: bool,
    viewport_needs_fit: bool,
    playback_playing: bool,
    new_canvas_open: bool,
    new_canvas_preserve: bool,
    new_canvas_error: Option<String>,
    export_open: bool,
    export_mode: ExportMode,
    export_scale: u32,
    export_path_input: String,
    export_status: Option<Result<String, String>>,
    layer_error: Option<String>,
    focused_input: Option<&'static str>,
    view: View,
    home_tab: bool,
    menu_open: Option<usize>,
    new_color_mode: crate::canvas::ColorMode,
    new_background: crate::ui::BackgroundChoice,
    new_advanced: bool,
    current_path: Option<PathBuf>,
    notice: Option<Result<String, String>>,
}

impl UiConvergenceSnapshot {
    fn capture(app: &PivxelApp) -> Self {
        let guard = app.shared_state.lock().expect("studio state lock");
        Self {
            revision: guard.revision,
            active_frame: guard.doc.active_frame,
            active_layer: guard.doc.active_layer,
            dims: (guard.doc.width, guard.doc.height),
            fps: guard.doc.fps,
            palette_len: guard.doc.palette.colors.len(),
            primary_color: guard.primary_color,
            active_tool: app.active_tool,
            ui_scale: app.ui_scale,
            viewport_zoom_bits: app.viewport.zoom.to_bits(),
            viewport_pan_bits: (
                app.viewport.pan.x.to_bits(),
                app.viewport.pan.y.to_bits(),
            ),
            viewport_show_grid: app.viewport.show_grid,
            viewport_needs_fit: app.viewport.needs_fit,
            playback_playing: app.playback.playing,
            new_canvas_open: app.new_canvas_modal.open,
            new_canvas_preserve: app.new_canvas_modal.preserve_existing,
            new_canvas_error: app.new_canvas_modal.error.clone(),
            export_open: app.export_modal.open,
            export_mode: app.export_modal.mode,
            export_scale: app.export_modal.scale,
            export_path_input: app.export_modal.path_input.clone(),
            export_status: app.export_modal.status.clone(),
            layer_error: app.layer_error.clone(),
            focused_input: app.focused_input,
            view: app.view,
            home_tab: app.home_tab,
            menu_open: app.menu.open,
            new_color_mode: app.new_canvas_modal.color_mode,
            new_background: app.new_canvas_modal.background,
            new_advanced: app.new_canvas_modal.advanced,
            current_path: app.current_path.clone(),
            notice: app.notice.clone(),
        }
    }
}

pub struct PivxelApp {
    pub shared_state: SharedStudioState,
    /// Named agent documents (MCP `doc` argument); `main.rs` swaps in the one the server uses.
    pub docs: std::sync::Arc<DocRegistry>,
    agents: AgentGalleryState,
    pub tool_ctrl: ToolController,
    pub active_tool: ToolKind,
    text_tool: crate::ui::canvas_view::TextToolState,
    pub viewport: CanvasViewportState,
    pub playback: PlaybackState,
    pub new_canvas_modal: NewCanvasModalState,
    pub export_modal: ExportModalState,
    pub prefs_modal: crate::ui::preferences::PreferencesModalState,
    pub tilemap_modal: crate::ui::tilemap_ui::TilemapModalState,
    pub transform_modal: crate::ui::transform_modal::TransformModalState,
    pub tag_modal: crate::ui::tag_modal::TagModalState,
    pub replace_color_modal: crate::ui::replace_color_modal::ReplaceColorModalState,
    pub pixel_snap_modal: PixelSnapModalState,
    pub stack_preview: StackPreviewState,
    pub mini_preview: MiniPreviewState,
    pub outline_modal: OutlineModalState,
    pub shade_modal: ShadeModalState,
    pub remap_modal: RemapPaletteModalState,
    pub hotkeys_modal: HotkeysModalState,
    pub audio: crate::audio::TimelineAudio,
    pub tile_dialogs: crate::ui::tilemap_ui::TileDialogs,
    tileset_panel: crate::ui::tilemap_ui::TilesetPanelState,
    pub mcp_status: McpStatus,
    pub mcp_port: Option<u16>,
    _http_handle: Option<McpHttpServerHandle>,

    window: Option<Arc<Window>>,
    blitter: Option<WgpuBlitter>,
    fb: PixelBuffer,
    skin: SkinAtlas,
    input: InputState,
    modifiers: ModifiersState,
    ui_scale: u32,
    focused_input: Option<&'static str>,
    active_slider: Option<&'static str>,
    palette_scroll: i32,
    layers_scroll: i32,
    timeline_scroll: i32,
    start_time: Instant,

    canvas_cache: CanvasCache,
    last_cursor_phys: Option<(f64, f64)>,
    last_phys_size: (u32, u32),
    surface_retry_count: u8,
    primary_hex_buf: String,
    last_synced_primary: RgbaColor,
    new_layer_name: String,
    layer_error: Option<String>,
    space_used_for_pan: bool,

    view: View,
    home_tab: bool,
    menu: MenuState,
    color_wheel: ColorWheelState,
    recent: RecentFiles,
    current_path: Option<PathBuf>,
    /// Document as last saved/opened; compared to detect unsaved changes.
    saved_doc: Option<CanvasDocument>,
    dirty_cache: (u64, bool),
    /// Main canvas revision last seen; an MCP repaint only opens the editor when it moved.
    last_seen_main_revision: u64,
    notice: Option<Result<String, String>>,
    exit_requested: bool,
    window_title: String,
    text_edit: TextEditState,
    new_was_open: bool,
    export_was_open: bool,
    prefs: crate::prefs::Preferences,
    /// UI scale actually in use (the preference, shrunk to fit small windows).
    applied_scale: u32,
    last_autosave: Instant,
    /// Real app only: preferences come from disk and changes are saved back.
    persist_prefs: bool,
    /// Cursor the last UI pass asked for, and what the window currently shows.
    cursor_want: CursorKind,
    cursor_applied: Option<(CursorKind, u32)>,
    cursor_cache: std::collections::HashMap<(CursorKind, u32), CustomCursor>,
    pub sheet_import: crate::ui::sheet_import_modal::SheetImportModalState,
    /// Lua mods from the mods folder, loaded when the window opens.
    pub mods: crate::mods::ModManager,
    /// The Mods menu rows, rebuilt when mods load.
    mod_menu: Vec<crate::mods::ModMenuEntry>,
}

impl PivxelApp {
    pub fn new(
        shared_state: SharedStudioState,
        mcp_status: McpStatus,
        http_handle: Option<McpHttpServerHandle>,
    ) -> Self {
        let primary_color = {
            let guard = shared_state.lock().expect("studio state lock");
            guard.primary_color
        };
        let initial_revision = shared_state.lock().expect("studio state lock").revision;
        let mcp_port = match &mcp_status {
            McpStatus::Listening(p) => Some(*p),
            _ => None,
        };

        Self {
            docs: DocRegistry::new_shared(shared_state.clone()),
            agents: AgentGalleryState::default(),
            shared_state,
            tool_ctrl: ToolController::new(),
            active_tool: ToolKind::Pencil,
            text_tool: Default::default(),
            viewport: CanvasViewportState::default(),
            playback: PlaybackState::default(),
            new_canvas_modal: NewCanvasModalState::default(),
            export_modal: ExportModalState::default(),
            prefs_modal: Default::default(),
            tilemap_modal: Default::default(),
            transform_modal: Default::default(),
            tag_modal: Default::default(),
            replace_color_modal: Default::default(),
            pixel_snap_modal: Default::default(),
            stack_preview: Default::default(),
            mini_preview: Default::default(),
            outline_modal: Default::default(),
            shade_modal: Default::default(),
            remap_modal: Default::default(),
            hotkeys_modal: Default::default(),
            audio: Default::default(),
            tile_dialogs: Default::default(),
            tileset_panel: Default::default(),
            mcp_status,
            mcp_port,
            _http_handle: http_handle,
            window: None,
            blitter: None,
            fb: PixelBuffer::new(640, 400),
            skin: SkinAtlas::new(),
            input: InputState::default(),
            modifiers: ModifiersState::empty(),
            ui_scale: 2,
            focused_input: None,
            active_slider: None,
            palette_scroll: 0,
            layers_scroll: 0,
            timeline_scroll: 0,
            start_time: Instant::now(),
            canvas_cache: CanvasCache::new(),
            last_cursor_phys: None,
            last_phys_size: (1200, 760),
            surface_retry_count: 0,
            primary_hex_buf: primary_color.to_hex(),
            last_synced_primary: primary_color,
            new_layer_name: String::new(),
            layer_error: None,
            space_used_for_pan: false,
            view: View::Editor,
            home_tab: true,
            menu: MenuState::default(),
            color_wheel: ColorWheelState::default(),
            recent: RecentFiles::default(),
            current_path: None,
            saved_doc: None,
            dirty_cache: (u64::MAX, false),
            last_seen_main_revision: initial_revision,
            notice: None,
            exit_requested: false,
            window_title: String::new(),
            text_edit: TextEditState::default(),
            new_was_open: false,
            export_was_open: false,
            prefs: crate::prefs::Preferences::default(),
            applied_scale: 2,
            last_autosave: Instant::now(),
            persist_prefs: false,
            cursor_want: CursorKind::Arrow,
            cursor_applied: None,
            cursor_cache: std::collections::HashMap::new(),
            sheet_import: Default::default(),
            mods: Default::default(),
            mod_menu: Vec::new(),
        }
    }

    pub fn framebuffer(&self) -> &PixelBuffer {
        &self.fb
    }

    /// Put the UI in a named state for headless snapshots (examples/ui_snapshot.rs).
    #[doc(hidden)]
    pub fn snapshot_scene(&mut self, scene: &str) {
        match scene {
            "new" => self.new_canvas_modal.open_new(),
            "export" => self.export_modal.open = true,
            "humans" => {
                let mut g = self.shared_state.lock().unwrap();
                g.doc = CanvasDocument::new_canvas(24, 16, RgbaColor::TRANSPARENT).unwrap();
                let ball = |d: &mut CanvasDocument, cx: i32, col: RgbaColor| {
                    crate::canvas::draw::ellipse(d, cx, 4, 7, 7, true, col);
                };
                ball(&mut g.doc, 3, RgbaColor::rgb(255, 160, 40));
                g.doc.add_frame();
                ball(&mut g.doc, 9, RgbaColor::rgb(255, 160, 40));
                g.doc.add_frame();
                ball(&mut g.doc, 15, RgbaColor::rgb(255, 160, 40));
                g.doc.select_frame(1).unwrap();
                g.doc.manage_layer("create", "Shadow").unwrap();
                g.doc.fill_rect(8, 12, 9, 2, RgbaColor::rgb(20, 20, 40));
                g.doc.set_layer_opacity(1, 128).unwrap();
                g.doc.manage_layer("lock", "Shadow").unwrap();
                g.selection = Some(crate::canvas::Selection::rect(7, 3, 11, 12));
                g.revision += 1;
                drop(g);
                self.viewport.onion_skin = true;
                self.active_tool = ToolKind::Select;
            }
            "export_cur" => {
                self.export_modal.open = true;
                self.export_modal.mode = ExportMode::Cursor;
                self.export_modal.path_input = "cursor.cur".into();
            }
            "home" => {
                self.home_tab = true;
                self.view = View::Home;
            }
            "menu" => self.menu.open = Some(0),
            "prefs" => self.prefs_modal.open_with(&self.prefs),
            "tiles" | "tile_edit" | "tile_terrain" | "tile_anim" => {
                let mut g = self.shared_state.lock().unwrap();
                g.doc = CanvasDocument::new_canvas(64, 48, RgbaColor::TRANSPARENT).unwrap();
                g.doc.add_tilemap_layer("Ground", 8, 8).unwrap();
                let grass = RgbaColor::rgb(92, 168, 72);
                let water = RgbaColor::rgb(60, 120, 210);
                let mut t1 = vec![grass; 64];
                t1[9] = RgbaColor::rgb(140, 210, 90);
                t1[44] = RgbaColor::rgb(140, 210, 90);
                let mut t2 = vec![water; 64];
                t2[18] = RgbaColor::rgb(150, 200, 255);
                t2[19] = RgbaColor::rgb(150, 200, 255);
                let t3: Vec<RgbaColor> = (0..64).map(|i| if (i % 8 + i / 8) % 3 == 0 { RgbaColor::rgb(150, 110, 70) } else { RgbaColor::rgb(190, 150, 100) }).collect();
                for t in [t1, t2, t3] {
                    g.doc.add_tile(Some(t)).unwrap();
                }
                g.doc.fill_tile_rect(0, 0, 7, 5, 1);
                g.doc.fill_tile_rect(4, 1, 6, 3, 2);
                g.doc.fill_tile_rect(0, 4, 7, 4, 3);
                g.active_tile = 2;
                g.revision += 1;
                drop(g);
                self.viewport.hovered_pixel = Some((12, 12));
                if scene == "tile_edit" {
                    self.tile_dialogs.editor.open_tile(1);
                }
                if scene == "tile_terrain" || scene == "tile_anim" {
                    let mut g = self.shared_state.lock().unwrap();
                    let t = g.doc.add_terrain("Water").unwrap();
                    g.doc.tileset.as_mut().unwrap().terrains[t].tiles[15] = 2;
                    g.doc.tileset.as_mut().unwrap().terrains[t].tiles[6] = 3;
                    g.doc.set_tile_anim(2, vec![2, 1], 300).unwrap();
                    g.active_terrain = Some(t);
                    g.revision += 1;
                    drop(g);
                    if scene == "tile_terrain" {
                        self.tile_dialogs.terrain.open_terrain(t);
                    } else {
                        self.tile_dialogs.anim.open_tile(2);
                    }
                }
            }
            "tilemap_new" => self.tilemap_modal.open(false),
            "wheel" => {
                self.shared_state.lock().unwrap().primary_color = RgbaColor::rgb(64, 160, 220);
            }
            _ => {}
        }
    }

    pub fn input_mut(&mut self) -> &mut InputState {
        &mut self.input
    }

    fn logical_fb_dims(phys_w: u32, phys_h: u32, ui_scale: u32) -> (u32, u32) {
        let scale = ui_scale.max(1);
        ((phys_w / scale).max(320), (phys_h / scale).max(200))
    }

    fn map_cursor_to_logical(
        pos_x: f64,
        pos_y: f64,
        phys_w: u32,
        phys_h: u32,
        ui_scale: u32,
    ) -> (i32, i32) {
        let (fb_w, fb_h) = Self::logical_fb_dims(phys_w, phys_h, ui_scale);
        let mx = (pos_x * fb_w as f64 / phys_w.max(1) as f64).floor() as i32;
        let my = (pos_y * fb_h as f64 / phys_h.max(1) as f64).floor() as i32;
        (mx, my)
    }

    /// Show the Home page first (used by the real app; tests start in the editor).
    pub fn start_on_home(&mut self) {
        self.prefs = crate::prefs::Preferences::load();
        self.persist_prefs = true;
        self.apply_prefs();
        self.recent = RecentFiles::load();
        self.home_tab = true;
        self.view = View::Home;
    }

    /// Push preference values into the parts of the app that use them.
    fn apply_prefs(&mut self) {
        self.skin.set_theme(self.prefs.theme);
        self.viewport.look = self.prefs.canvas_look();
        self.ui_scale = self.prefs.ui_scale;
        self.applied_scale = 0;
        self.viewport.needs_fit = true;
    }

    /// Largest UI scale up to `want` that still leaves room for the editor.
    fn fit_scale(want: u32, phys_w: u32, phys_h: u32) -> u32 {
        (1..=want.clamp(1, 4)).rev().find(|s| phys_w / s >= 600 && phys_h / s >= 380).unwrap_or(1)
    }

    /// Save the open project every few minutes when autosave is on.
    fn autosave_tick(&mut self) {
        if self.text_tool.is_editing() { return; }
        let mins = self.prefs.autosave_minutes;
        if mins == 0 || self.last_autosave.elapsed().as_secs() < mins as u64 * 60 {
            return;
        }
        self.last_autosave = Instant::now();
        let Some(path) = self.current_path.clone().filter(|p| project::is_project_path(p)) else { return };
        if self.tool_ctrl.is_stroke_active() || !self.is_dirty() {
            return;
        }
        let doc = self.shared_state.lock().expect("studio state lock").doc.clone();
        match project::save_project(&doc, &path) {
            Ok(()) => {
                self.mark_saved();
                self.set_notice(Ok(format!("Autosaved {}", project::display_name(Some(&path)))));
            }
            Err(e) => self.set_notice(Err(format!("Autosave failed: {}", e))),
        }
    }

    /// Copy an agent document into the main editor as one undo step.
    fn open_agent_copy(&mut self, name: &str) {
        let Some(src) = self.docs.get(name) else {
            self.set_notice(Err(format!("Document '{}' is closed", name)));
            return;
        };
        let doc = src.lock().unwrap_or_else(|e| e.into_inner()).doc.clone();
        {
            let mut g = self.shared_state.lock().expect("studio state lock");
            let snapshot = g.doc.clone();
            g.history.push(snapshot);
            g.doc = doc;
            g.selection = None;
            g.revision += 1;
        }
        self.current_path = None;
        self.view = View::Editor;
        self.set_notice(Ok(format!("Opened a copy of '{}'", name)));
    }

    fn menu_context(&self) -> MenuContext {
        let g = self.shared_state.lock().expect("studio state lock");
        MenuContext {
            editor: self.view == View::Editor,
            can_undo: g.history.can_undo(),
            can_redo: g.history.can_redo(),
            has_reference: g.reference.is_some(),
            many_layers: g.doc.frames[0].layers.len() > 1,
            many_frames: g.doc.frames.len() > 1,
            playing: self.playback.playing,
            grid: self.viewport.show_grid,
            has_selection: g.selection.is_some(),
            has_clipboard: g.clipboard.is_some(),
            onion: self.viewport.onion_skin,
            layer_locked: g.doc.active_layer_ref().locked,
            tile_layer: g.doc.is_tile_layer(),
            can_transform: !g.doc.is_tile_layer() && !g.doc.active_layer_ref().locked && g.doc.active_layer_ref().text.is_none(),
            mirror_x: g.mirror_x,
            mirror_y: g.mirror_y,
            iso: g.iso,
            iso_tile_w: g.iso_tile_w,
            can_merge_down: {
                let (layers, i) = (&g.doc.frames[0].layers, g.doc.active_layer);
                i > 0 && layers[i].tiles.is_none() && layers[i - 1].tiles.is_none() && !layers[i - 1].locked
            },
            text_layer: g.doc.active_layer_ref().text.is_some(),
            can_move_layer_up: g.doc.active_layer + 1 < g.doc.frames[0].layers.len(),
            can_move_layer_down: g.doc.active_layer > 0,
            crop_off_tile_grid: match (g.doc.tile_grid_step(), g.selection.as_ref().and_then(|s| s.clamped(g.doc.width, g.doc.height))) {
                (Some((tw, th)), Some(s)) => s.x as u32 % tw != 0 || s.y as u32 % th != 0,
                _ => false,
            },
            tiled: g.tiled,
            tiled_dim: g.tiled_dim,
            stack_preview: self.stack_preview.open,
            mini_preview: self.mini_preview.open,
            has_audio: self.audio.has_track(),
        }
    }

    fn sprite_label(&mut self) -> String {
        let name = project::display_name(self.current_path.as_deref());
        if self.is_dirty() {
            format!("{} *", name)
        } else {
            name
        }
    }

    /// Unsaved changes = pixels/layers/frames/palette differ from the last save/open.
    pub fn is_dirty(&mut self) -> bool {
        let g = self.shared_state.lock().expect("studio state lock");
        if self.dirty_cache.0 == g.revision {
            return self.dirty_cache.1;
        }
        let dirty = match &self.saved_doc {
            None => {
                drop(g);
                self.mark_saved();
                return false;
            }
            Some(s) => {
                let d = &g.doc;
                s.width != d.width
                    || s.height != d.height
                    || s.frames != d.frames
                    || s.palette != d.palette
                    || s.fps != d.fps
                    || s.color_mode != d.color_mode
            }
        };
        self.dirty_cache = (g.revision, dirty);
        dirty
    }

    fn mark_saved(&mut self) {
        let g = self.shared_state.lock().expect("studio state lock");
        self.saved_doc = Some(g.doc.clone());
        self.dirty_cache = (g.revision, false);
    }

    /// Ask before throwing away unsaved work. Returns true to continue.
    fn confirm_discard(&mut self) -> bool {
        if !self.is_dirty() {
            return true;
        }
        let name = project::display_name(self.current_path.as_deref());
        let answer = rfd::MessageDialog::new()
            .set_title("Pivxel")
            .set_description(format!("Save changes to {} first?", name))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .set_level(rfd::MessageLevel::Warning)
            .show();
        match answer {
            rfd::MessageDialogResult::Yes => self.save(false),
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn set_notice(&mut self, n: Result<String, String>) {
        self.notice = Some(n);
    }

    /// (Re)load the Lua mods. At startup only problems are reported;
    /// Mods > Reload always says what loaded.
    fn reload_mods(&mut self, announce: bool) {
        let Some(dir) = crate::mods::mods_dir() else {
            if announce {
                self.set_notice(Err("No config folder for mods (APPDATA is not set)".into()));
            }
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let summary = self.mods.reload(&dir, &self.shared_state);
        self.mod_menu = self.mods.menu_entries();
        let problems = !self.mods.warnings.is_empty() || self.mods.mods().any(|m| m.error.is_some());
        if announce || problems {
            self.set_notice(if problems { Err(summary) } else { Ok(summary) });
        }
    }

    fn open_mods_folder(&mut self) {
        let Some(dir) = crate::mods::mods_dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(windows)]
        let opener = "explorer";
        #[cfg(target_os = "macos")]
        let opener = "open";
        #[cfg(all(unix, not(target_os = "macos")))]
        let opener = "xdg-open";
        if let Err(e) = std::process::Command::new(opener).arg(&dir).spawn() {
            self.set_notice(Err(format!("Couldn't open {}: {}", dir.display(), e)));
        }
    }

    fn open_dialog(&mut self, start_dir: Option<&Path>) {
        if !self.confirm_discard() {
            return;
        }
        let mut dlg = rfd::FileDialog::new()
            .add_filter(
                "Pivxel sprite, PNG or Aseprite",
                &[project::PROJECT_EXT, project::BINARY_EXT, "png", "json", "aseprite", "ase"],
            )
            .add_filter("Pivxel project (.pivxel, .pvx)", &[project::PROJECT_EXT, project::BINARY_EXT, "json"])
            .add_filter("PNG image", &["png"])
            .add_filter("Aseprite file", &["aseprite", "ase"]);
        if let Some(d) = start_dir {
            dlg = dlg.set_directory(d);
        }
        if let Some(path) = dlg.pick_file() {
            self.open_path_unchecked(&path);
        }
    }

    /// Load a sprite into the editor (caller already confirmed discarding).
    pub fn open_path_unchecked(&mut self, path: &Path) {
        match project::open_any_with_notes(path) {
            Ok((doc, notes)) => {
                self.tool_ctrl.abort_stroke();
                {
                    let mut g = self.shared_state.lock().expect("studio state lock");
                    g.doc = doc;
                    g.history.clear();
                    g.revision += 1;
                }
                self.current_path = Some(path.to_path_buf());
                self.mark_saved();
                self.viewport.reset_view();
                self.recent.push(path);
                self.recent.save();
                self.view = View::Editor;
                let mut msg = format!("Opened {}", project::display_name(Some(path)));
                if !notes.is_empty() {
                    msg.push_str(&format!(" (not imported: {})", notes.join(", ")));
                }
                self.set_notice(Ok(msg));
            }
            Err(e) => self.set_notice(Err(e)),
        }
    }

    /// Save to the current project path, or ask for one. Returns true on success.
    fn save(&mut self, save_as: bool) -> bool {
        let target = match (&self.current_path, save_as) {
            (Some(p), false) if project::is_project_path(p) => Some(p.clone()),
            _ => self.pick_save_path(false),
        };
        let Some(path) = target else { return false };
        self.write_project_to(&path)
    }

    /// Ask for a `.pvx` binary project path and save compact binary format.
    fn save_binary(&mut self) -> bool {
        let Some(path) = self.pick_save_path(true) else { return false };
        self.write_project_to(&path)
    }

    fn pick_save_path(&self, binary_default: bool) -> Option<PathBuf> {
        let ext = if binary_default { project::BINARY_EXT } else { project::PROJECT_EXT };
        let default_name = self
            .current_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.{}", s.to_string_lossy(), ext))
            .unwrap_or_else(|| format!("sprite.{}", ext));
        let mut dlg = rfd::FileDialog::new();
        if binary_default {
            dlg = dlg
                .add_filter("Pivxel Binary project (*.pvx)", &[project::BINARY_EXT])
                .add_filter("Pivxel JSON project (*.pivxel)", &[project::PROJECT_EXT]);
        } else {
            dlg = dlg
                .add_filter("Pivxel JSON project (*.pivxel)", &[project::PROJECT_EXT])
                .add_filter("Pivxel Binary project (*.pvx)", &[project::BINARY_EXT]);
        }
        dlg = dlg.set_file_name(&default_name);
        if let Some(dir) = self.current_path.as_deref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        dlg.save_file().map(|mut p| {
            if p.extension().is_none() {
                p.set_extension(ext);
            }
            p
        })
    }

    fn write_project_to(&mut self, path: &Path) -> bool {
        let res = {
            let g = self.shared_state.lock().expect("studio state lock");
            project::save_project(&g.doc, path)
        };
        match res {
            Ok(()) => {
                self.current_path = Some(path.to_path_buf());
                self.mark_saved();
                self.recent.push(path);
                self.recent.save();
                self.set_notice(Ok(format!("Saved {}", project::display_name(Some(path)))));
                true
            }
            Err(e) => {
                self.set_notice(Err(e));
                false
            }
        }
    }

    fn open_new_sprite_dialog(&mut self) {
        if !self.confirm_discard() {
            return;
        }
        self.new_canvas_modal.open_new();
    }

    /// Point the export path at a sensible folder: keep a full path the user
    /// already chose, otherwise use the sprite's folder (or the last folder used)
    /// and name the file after the sprite.
    fn prepare_export_path(&mut self) {
        let current = std::path::PathBuf::from(self.export_modal.path_input.trim());
        let has_dir = current.parent().map_or(false, |p| !p.as_os_str().is_empty());
        if has_dir {
            return;
        }
        let ext = match self.export_modal.mode {
            crate::ui::ExportMode::Gif => "gif",
            crate::ui::ExportMode::Cursor => "cur",
            crate::ui::ExportMode::Tilemap => "tmj",
            _ => "png",
        };
        let stem = self
            .current_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| match self.export_modal.mode {
                crate::ui::ExportMode::SpriteSheet => "spritesheet".into(),
                crate::ui::ExportMode::Gif => "animation".into(),
                crate::ui::ExportMode::Cursor => "cursor".into(),
                crate::ui::ExportMode::Tilemap => "level".into(),
                _ => "sprite".into(),
            });
        let dir = self
            .current_path
            .as_deref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .or_else(|| self.recent.folders().into_iter().next())
            .or_else(|| std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Pictures")));
        if let Some(dir) = dir {
            self.export_modal.path_input = dir.join(format!("{}.{}", stem, ext)).display().to_string();
        }
    }

    fn perform_home(&mut self, action: HomeAction) {
        match action {
            HomeAction::NewSprite => self.open_new_sprite_dialog(),
            HomeAction::Open => self.open_dialog(None),
            HomeAction::OpenInFolder(dir) => self.open_dialog(Some(&dir)),
            HomeAction::OpenRecent(path) => {
                if !path.exists() {
                    self.set_notice(Err(format!("Not found: {}", path.display())));
                } else if self.confirm_discard() {
                    self.open_path_unchecked(&path);
                }
            }
            HomeAction::ForgetRecent(path) => {
                self.recent.remove(&path);
                self.recent.save();
            }
        }
    }

    fn perform_menu(&mut self, action: MenuAction) {
        use MenuAction::*;
        self.finish_text_edit();
        let state = self.shared_state.clone();
        match action {
            NewSprite => self.open_new_sprite_dialog(),
            Open => self.open_dialog(None),
            Save => {
                self.save(false);
            }
            SaveAs => {
                self.save(true);
            }
            SaveBinary => {
                self.save_binary();
            }
            Export => {
                self.export_modal.status = None;
                self.export_modal.open = true;
            }
            ShowHome => {
                self.home_tab = true;
                self.view = View::Home;
            }
            ShowAgents => {
                self.view = View::Agents;
            }
            Exit => {
                if self.confirm_discard() {
                    self.exit_requested = true;
                }
            }
            Undo | Redo => {
                self.tool_ctrl.abort_stroke();
                let mut g = state.lock().expect("studio state lock");
                if action == Undo {
                    g.undo();
                } else {
                    g.redo();
                }
            }
            ResizeCanvas => {
                let g = state.lock().expect("studio state lock");
                let (w, h, m) = (g.doc.width, g.doc.height, g.doc.color_mode);
                drop(g);
                self.new_canvas_modal.open_resize(w, h, m);
            }
            LoadReference => {
                if let Some(p) = rfd::FileDialog::new().add_filter("PNG image", &["png"]).pick_file() {
                    match crate::canvas::ReferenceImage::load(&p, 0, 0, 102) {
                        Ok(mut r) => {
                            let mut g = state.lock().expect("studio state lock");
                            r.fit_to_canvas(g.doc.width, g.doc.height);
                            g.reference = Some(r);
                            g.revision += 1;
                        }
                        Err(e) => self.set_notice(Err(e)),
                    }
                }
            }
            ClearReference => {
                let mut g = state.lock().expect("studio state lock");
                if g.reference.take().is_some() {
                    g.revision += 1;
                }
            }
            NewLayer => {
                let mut g = state.lock().expect("studio state lock");
                let n = (1..).find(|i| !g.doc.frames[0].layers.iter().any(|l| l.name == format!("Layer {}", i))).unwrap_or(1);
                let _ = g.apply_manage_layer("create", &format!("Layer {}", n));
            }
            DuplicateLayer => {
                let mut g = state.lock().expect("studio state lock");
                if let Err(e) = g.apply_duplicate_layer() {
                    drop(g);
                    self.set_notice(Err(e));
                }
            }
            MoveLayerUp => {
                let mut g = state.lock().expect("studio state lock");
                if let Err(e) = g.apply_move_layer(1) {
                    drop(g);
                    self.set_notice(Err(e));
                }
            }
            MoveLayerDown => {
                let mut g = state.lock().expect("studio state lock");
                if let Err(e) = g.apply_move_layer(-1) {
                    drop(g);
                    self.set_notice(Err(e));
                }
            }
            DeleteLayer => {
                let mut g = state.lock().expect("studio state lock");
                let name = g.doc.active_layer_ref().name.clone();
                if let Err(e) = g.apply_manage_layer("delete", &name) {
                    drop(g);
                    self.set_notice(Err(e));
                }
            }
            FlipLayerH | FlipLayerV => {
                let axis = if action == FlipLayerH { "x" } else { "y" };
                let mut g = state.lock().expect("studio state lock");
                let _ = g.apply_edit(|d| crate::canvas::draw::flip(d, axis));
            }
            AddFrame => state.lock().expect("studio state lock").apply_add_frame(),
            DuplicateFrame => state.lock().expect("studio state lock").apply_duplicate_frame(),
            DeleteFrame => {
                let _ = state.lock().expect("studio state lock").apply_delete_frame();
            }
            PlayPause => self.playback.toggle(),
            ToggleGrid => self.viewport.show_grid = !self.viewport.show_grid,
            ZoomIn => self.viewport.zoom = (self.viewport.zoom * 1.25).clamp(1.0, 64.0),
            ZoomOut => self.viewport.zoom = (self.viewport.zoom / 1.25).clamp(1.0, 64.0),
            FitView => self.viewport.reset_view(),
            ToggleUiScale => {
                self.ui_scale = self.ui_scale % 4 + 1;
                self.viewport.needs_fit = true;
            }
            SelectAll => self.selection_command('a'),
            Deselect => self.selection_command('d'),
            Cut => self.selection_command('x'),
            Copy => self.selection_command('c'),
            Paste => self.selection_command('v'),
            DeleteSelection => {
                self.tool_ctrl.abort_stroke();
                state.lock().expect("studio state lock").delete_selection();
            }
            ToggleOnion => self.viewport.onion_skin = !self.viewport.onion_skin,
            Preferences => self.prefs_modal.open_with(&self.prefs),
            NewTilemapLayer => self.tilemap_modal.open(false),
            ConvertToTilemap => self.tilemap_modal.open(true),
            ToggleLayerLock => {
                let mut g = state.lock().expect("studio state lock");
                let name = g.doc.active_layer_ref().name.clone();
                let _ = g.apply_manage_layer("toggle_lock", &name);
            }
            LoadPalette => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Palette (.gpl, .pal, .hex)", &["gpl", "pal", "hex", "txt"])
                    .pick_file()
                {
                    match crate::canvas::palette::load_palette_file(&p) {
                        Ok(colors) => {
                            let n = colors.len();
                            let result = state.lock().expect("studio state lock").apply_set_palette(colors);
                            self.set_notice(result.map(|_| format!("Loaded {} colors from {}", n, project::display_name(Some(&p)))));
                        }
                        Err(e) => self.set_notice(Err(e)),
                    }
                }
            }
            SavePalette => {
                if let Some(mut p) = rfd::FileDialog::new()
                    .add_filter("GIMP / Aseprite palette (.gpl)", &["gpl"])
                    .add_filter("JASC palette (.pal)", &["pal"])
                    .add_filter("Hex list (.hex)", &["hex"])
                    .set_file_name("palette.gpl")
                    .save_file()
                {
                    if p.extension().is_none() {
                        p.set_extension("gpl");
                    }
                    let colors = state.lock().expect("studio state lock").doc.palette.colors.clone();
                    let format = crate::canvas::PaletteFormat::from_path(&p);
                    let result = crate::canvas::palette::save_palette_file(&p, &colors, format);
                    self.set_notice(result.map(|_| format!("Saved {} colors to {}", colors.len(), project::display_name(Some(&p)))));
                }
            }
            TfCw | TfCcw | Tf180 | TfFlipH | TfFlipV | TfDouble | TfHalf => {
                use crate::canvas::Transform;
                self.tool_ctrl.abort_stroke();
                let mut g = state.lock().expect("studio state lock");
                let (w, h) = g.selection.as_ref().map_or((g.doc.width, g.doc.height), |s| (s.w, s.h));
                let op = match action {
                    TfCw => Transform::Rotate90Cw,
                    TfCcw => Transform::Rotate90Ccw,
                    Tf180 => Transform::Rotate180,
                    TfFlipH => Transform::FlipH,
                    TfFlipV => Transform::FlipV,
                    TfDouble => Transform::ScaleTo(w * 2, h * 2),
                    _ => Transform::ScaleTo(w.div_ceil(2), h.div_ceil(2)),
                };
                let result = g.transform_selection(op);
                drop(g);
                if let Err(e) = result {
                    self.set_notice(Err(e));
                }
            }
            TfCustom => {
                let g = state.lock().expect("studio state lock");
                let (w, h) = g.selection.as_ref().map_or((g.doc.width, g.doc.height), |s| (s.w, s.h));
                drop(g);
                self.focused_input = None;
                self.transform_modal.open_for(w, h);
            }
            ToggleMirrorX | ToggleMirrorY => {
                let mut g = state.lock().expect("studio state lock");
                if action == ToggleMirrorX {
                    g.mirror_x = !g.mirror_x;
                } else {
                    g.mirror_y = !g.mirror_y;
                }
                g.revision += 1;
            }
            ToggleIso => {
                let mut g = state.lock().expect("studio state lock");
                g.iso = !g.iso;
            }
            IsoTile8 | IsoTile16 | IsoTile32 => {
                let mut g = state.lock().expect("studio state lock");
                g.iso_tile_w = match action {
                    IsoTile8 => 8,
                    IsoTile16 => 16,
                    _ => 32,
                };
                // Picking a tile size implies you want to see the grid.
                g.iso = true;
            }
            RasterizeText => {
                self.tool_ctrl.abort_stroke();
                let result = state.lock().expect("studio state lock").apply_rasterize_text_layer();
                self.active_tool = ToolKind::Pencil;
                self.focused_input = None;
                self.canvas_cache.clear_interaction();
                self.set_notice(result.map(|_| "Converted text layer to pixels".to_string()));
            }
            MergeDown | Flatten | CropToSelection | Autocrop | ReverseFrames => {
                self.tool_ctrl.abort_stroke();
                let range = self.tag_modal.range_anchor;
                let mut g = state.lock().expect("studio state lock");
                let crop_msg = |r: crate::canvas::Selection| format!("Cropped to {}x{} (from {},{})", r.w, r.h, r.x, r.y);
                let result = match action {
                    MergeDown => g.apply_merge_layer_down(),
                    Flatten => g.apply_flatten(),
                    CropToSelection => g.apply_crop_to_selection().map(crop_msg),
                    Autocrop => g.apply_autocrop().map(crop_msg),
                    _ => {
                        // Shift+clicked range in the timeline, else every frame.
                        let active = g.doc.active_frame;
                        let (from, to) = match range {
                            Some(a) if a != active => (a.min(active), a.max(active)),
                            _ => (0, g.doc.frames.len() - 1),
                        };
                        g.apply_reverse_frames(from, to).map(|_| format!("Reversed frames F{}-F{}", from + 1, to + 1))
                    }
                };
                drop(g);
                self.set_notice(result);
            }
            ReplaceColor => {
                let g = state.lock().expect("studio state lock");
                let (from, to) = (g.primary_color, g.secondary_color);
                drop(g);
                self.focused_input = None;
                self.replace_color_modal.open_with(from, to);
            }
            ImportSpriteSheet => {
                if !self.confirm_discard() {
                    return;
                }
                if let Some(p) = rfd::FileDialog::new().add_filter("PNG sprite sheet", &["png"]).pick_file() {
                    self.focused_input = None;
                    if let Err(e) = self.sheet_import.open_path(&p) {
                        self.set_notice(Err(e));
                    }
                }
            }
            PixelArtSnapper => {
                if !self.confirm_discard() {
                    return;
                }
                if let Some(p) = rfd::FileDialog::new().add_filter("PNG image", &["png"]).pick_file() {
                    self.focused_input = None;
                    if let Err(e) = self.pixel_snap_modal.open_path(&p) {
                        self.set_notice(Err(e));
                    }
                }
            }
            TiledOff | TiledBoth | TiledX | TiledY => {
                let mut g = state.lock().expect("studio state lock");
                g.tiled = match action {
                    TiledBoth => crate::canvas::TiledMode::Both,
                    TiledX => crate::canvas::TiledMode::X,
                    TiledY => crate::canvas::TiledMode::Y,
                    _ => crate::canvas::TiledMode::Off,
                };
            }
            ToggleTiledDim => {
                let mut g = state.lock().expect("studio state lock");
                g.tiled_dim = !g.tiled_dim;
            }
            ToggleStackPreview => {
                self.stack_preview.toggle();
            }
            ToggleMiniPreview => {
                self.mini_preview.toggle();
            }
            Outline => {
                let primary = state.lock().expect("studio state lock").primary_color;
                self.outline_modal.open_with(primary);
            }
            AutoShade => {
                self.shade_modal.open_fresh();
            }
            RemapPalette => {
                self.remap_modal.open_fresh();
            }
            ToolHotkeys => {
                self.hotkeys_modal.open_with(&self.prefs.tool_hotkeys);
            }
            LoadAudio => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Audio files", &["wav", "mp3", "ogg", "flac"])
                    .pick_file()
                {
                    let res = self.audio.load_file(&p);
                    self.set_notice(res);
                }
            }
            FitFramesToAudio => {
                if let Some(track) = &self.audio.track {
                    const MAX_FIT_FRAMES: usize = 1000;
                    let dur = track.duration_secs;
                    let mut g = state.lock().expect("studio state lock");
                    let fps = g.doc.fps.max(1);
                    let raw_target = (dur * fps as f64).ceil().max(1.0) as usize;
                    let capped = !self.prefs.unlimited_audio_frames && raw_target > MAX_FIT_FRAMES;
                    let target = if self.prefs.unlimited_audio_frames {
                        raw_target
                    } else {
                        raw_target.min(MAX_FIT_FRAMES)
                    };
                    let cur = g.doc.frames.len();
                    if target != cur {
                        let snap = g.doc.clone();
                        if target > cur {
                            let w = g.doc.width;
                            let h = g.doc.height;
                            let template_layers: Vec<_> = g.doc.frames[0]
                                .layers
                                .iter()
                                .map(|l| crate::canvas::Layer {
                                    name: l.name.clone(),
                                    visible: l.visible,
                                    pixels: vec![crate::canvas::RgbaColor::TRANSPARENT; (w as usize) * (h as usize)],
                                    opacity: l.opacity,
                                    locked: l.locked,
                                    blend: l.blend,
                                    tiles: l.tiles.as_ref().map(|t| crate::canvas::tilemap::TileGrid::new(t.cols, t.rows)),
                                    text: None,
                                })
                                .collect();
                            for _ in cur..target {
                                g.doc.frames.push(crate::canvas::Frame {
                                    layers: template_layers.clone(),
                                    duration_ms: None,
                                });
                            }
                        } else {
                            g.doc.frames.truncate(target);
                            g.doc.active_frame = g.doc.active_frame.min(target - 1);
                            g.doc.normalize_tags();
                        }
                        g.history.push(snap);
                        g.revision += 1;
                    }
                    drop(g);
                    let msg = if capped {
                        format!("Fitted {} frames to audio (capped at {})", target, MAX_FIT_FRAMES)
                    } else {
                        format!("Fitted {} frames to audio ({:.1}s @ {}fps)", target, dur, fps)
                    };
                    self.set_notice(Ok(msg));
                }
            }
            ClearAudio => {
                self.audio.clear();
                self.set_notice(Ok("Cleared timeline audio".to_string()));
            }
            ModCommand(i) => {
                self.tool_ctrl.abort_stroke();
                self.canvas_cache.clear_interaction();
                let result = self.mods.run(i, &state);
                self.set_notice(result);
            }
            ReloadMods => self.reload_mods(true),
            OpenModsFolder => self.open_mods_folder(),
        }
    }

    fn finish_text_edit(&mut self) {
        if self.text_tool.finish(&self.shared_state) {
            self.focused_input = None;
        }
    }

    /// Replace the sprite with one made by File > Import Sprite Sheet.
    fn install_imported_sheet(&mut self, doc: CanvasDocument, msg: String) {
        self.tool_ctrl.abort_stroke();
        {
            let mut g = self.shared_state.lock().expect("studio state lock");
            g.doc = doc;
            g.selection = None;
            g.history.clear();
            g.revision += 1;
        }
        self.current_path = None;
        self.mark_saved();
        self.viewport.reset_view();
        self.view = View::Editor;
        self.set_notice(Ok(msg));
    }

    fn handle_shortcuts(&mut self) {
        if let Some((frame, layer)) = self.text_tool.target() {
            let selection_changed = {
                let g = self.shared_state.lock().expect("studio state lock");
                g.doc.active_frame != frame || g.doc.active_layer != layer
            };
            if selection_changed { self.finish_text_edit(); }
        }
        if self.text_tool.is_editing() {
            let command = self.input.ctrl && self.input.keys_pressed.iter().any(|key| {
                match key {
                    SimpleKey::Char(c) => matches!(*c, 's' | 'e' | 'z' | 'y' | 'n' | 'o'),
                    _ => false,
                }
            });
            if command {
                self.finish_text_edit();
            } else {
                self.text_tool.handle_keyboard(&self.shared_state, &self.input);
                if self.input.key_pressed(SimpleKey::Escape) {
                    self.focused_input = None;
                }
                return;
            }
        }
        if self.focused_input.is_some() || self.new_canvas_modal.open || self.export_modal.open || self.prefs_modal.open || self.tile_dialogs.any_open() || self.tilemap_modal.open || self.transform_modal.open || self.tag_modal.open || self.replace_color_modal.open || self.pixel_snap_modal.open || self.sheet_import.open || self.outline_modal.open || self.shade_modal.open || self.remap_modal.open || self.hotkeys_modal.open {
            if self.input.key_pressed(SimpleKey::Escape) {
                if self.focused_input.is_some() {
                    self.focused_input = None;
                } else if self.hotkeys_modal.open && self.hotkeys_modal.listening.is_some() {
                    // Let hotkeys modal consume Esc to cancel key capture without closing.
                } else {
                    self.new_canvas_modal.open = false;
                    self.export_modal.open = false;
                    self.prefs_modal.open = false;
                    self.tile_dialogs.close_all();
                    self.tilemap_modal.open = false;
                    self.transform_modal.open = false;
                    self.tag_modal.open = false;
                    self.tag_modal.range_anchor = None;
                    self.replace_color_modal.open = false;
                    self.pixel_snap_modal.open = false;
                    self.sheet_import.open = false;
                    self.outline_modal.open = false;
                    self.shade_modal.open = false;
                    self.remap_modal.open = false;
                    self.hotkeys_modal.open = false;
                }
            }
            return;
        }

        let cmd = self.input.ctrl;
        let shift = self.input.shift;

        let keys = self.input.keys_pressed.clone();
        for k in keys {
            if let SimpleKey::Char(c) = k {
                let lower = c.to_ascii_lowercase();
                // Mod shortcuts (always Ctrl or Alt; Pivxel's own are never given to mods).
                if cmd || self.input.alt {
                    if let Some(i) = self.mods.command_for_shortcut(cmd, shift, self.input.alt, lower) {
                        self.menu.open = None;
                        self.perform_menu(MenuAction::ModCommand(i));
                        continue;
                    }
                }
                if cmd && matches!(lower, '=' | '+' | '-' | '0') {
                    self.perform_menu(match lower {
                        '-' => MenuAction::ZoomOut,
                        '0' => MenuAction::FitView,
                        _ => MenuAction::ZoomIn,
                    });
                } else if cmd && matches!(lower, 'n' | 'o' | 's' | 'e') {
                    self.menu.open = None;
                    self.perform_menu(match lower {
                        'n' => MenuAction::NewSprite,
                        'o' => MenuAction::Open,
                        's' if shift => MenuAction::SaveAs,
                        's' => MenuAction::Save,
                        _ => MenuAction::Export,
                    });
                    return;
                } else if cmd && !shift && lower == 'z' {
                    self.tool_ctrl.abort_stroke();
                    self.canvas_cache.clear_interaction();
                    let mut guard = self.shared_state.lock().expect("studio state lock");
                    guard.undo();
                } else if (cmd && lower == 'y') || (cmd && shift && lower == 'z') {
                    self.tool_ctrl.abort_stroke();
                    self.canvas_cache.clear_interaction();
                    let mut guard = self.shared_state.lock().expect("studio state lock");
                    guard.redo();
                } else if cmd && lower == ',' {
                    self.prefs_modal.open_with(&self.prefs);
                } else if cmd && matches!(lower, 'a' | 'd' | 'c' | 'x' | 'v') {
                    self.selection_command(lower);
                } else if !cmd {
                    if matches!(lower, 'x' | 'y' | 'r') {
                        use crate::canvas::tilemap::{transform_flags, TileOp};
                        let mut g = self.shared_state.lock().expect("studio state lock");
                        if g.doc.is_tile_layer() {
                            let op = match lower {
                                'x' => TileOp::FlipH,
                                'y' => TileOp::FlipV,
                                _ => TileOp::RotateCw,
                            };
                            let square = g.doc.tileset.as_ref().is_some_and(|t| t.square());
                            g.tile_flags = transform_flags(g.tile_flags, op, square);
                            g.active_terrain = None;
                            g.revision += 1;
                        } else if lower == 'x' {
                            g.swap_colors();
                        }
                    }
                    if matches!(lower, '[' | ']') {
                        let mut g = self.shared_state.lock().expect("studio state lock");
                        let next = if lower == '[' { g.brush_size.saturating_sub(1) } else { g.brush_size + 1 };
                        g.set_brush_size(next);
                    }
                    if matches!(lower, 'h' | 'j') {
                        let tile = self.shared_state.lock().expect("studio state lock").doc.is_tile_layer();
                        if !tile {
                            self.perform_menu(if lower == 'h' { MenuAction::ToggleMirrorX } else { MenuAction::ToggleMirrorY });
                        }
                    }
                    if lower == 'k' {
                        self.perform_menu(MenuAction::ToggleIso);
                    }
                    let next_tool = self.prefs.tool_hotkeys.tool_for(lower, shift);
                    if let Some(tool) = next_tool {
                        if tool != self.active_tool {
                            if self.tool_ctrl.is_stroke_active() {
                                let mut guard =
                                    self.shared_state.lock().expect("studio state lock");
                                self.tool_ctrl.end_stroke(&mut guard);
                            }
                            self.canvas_cache.clear_interaction();
                            self.active_tool = tool;
                        }
                    }
                }
            }
        }

        for k in self.input.keys_pressed.clone() {
            match k {
                SimpleKey::Escape => {
                    let mut g = self.shared_state.lock().expect("studio state lock");
                    if g.selection.take().is_some() {
                        g.revision += 1;
                    }
                }
                SimpleKey::Delete | SimpleKey::Backspace => {
                    self.tool_ctrl.abort_stroke();
                    self.shared_state.lock().expect("studio state lock").delete_selection();
                }
                SimpleKey::Left | SimpleKey::Right | SimpleKey::Up | SimpleKey::Down
                    if self.active_tool == ToolKind::Move =>
                {
                    let step = if shift { 8 } else { 1 };
                    let (dx, dy) = match k {
                        SimpleKey::Left => (-step, 0),
                        SimpleKey::Right => (step, 0),
                        SimpleKey::Up => (0, -step),
                        _ => (0, step),
                    };
                    let mut g = self.shared_state.lock().expect("studio state lock");
                    self.tool_ctrl.nudge(&mut g, dx, dy);
                }
                _ => {}
            }
        }

        if self.input.space_pressed {
            self.space_used_for_pan = false;
        }
        if self.input.space_released && !self.space_used_for_pan {
            self.playback.toggle();
        }
    }

    /// Ctrl+A select all, D deselect, C copy, X cut, V paste (then Move).
    fn selection_command(&mut self, key: char) {
        self.tool_ctrl.abort_stroke();
        self.canvas_cache.clear_interaction();
        let mut g = self.shared_state.lock().expect("studio state lock");
        match key {
            'a' => g.selection = Some(crate::canvas::Selection::all(&g.doc)),
            'd' => g.selection = None,
            'c' => {
                g.copy_selection();
            }
            'x' => {
                g.cut_selection();
            }
            'v' => {
                if g.paste() {
                    drop(g);
                    self.active_tool = ToolKind::Move;
                    return;
                }
            }
            _ => {}
        }
        g.revision += 1;
    }

    fn has_selection(&self) -> bool {
        self.view == View::Editor
            && self.shared_state.lock().map_or(false, |g| g.selection.is_some())
    }

    fn render_ui_pass(&mut self) -> (UiConvergenceSnapshot, UiConvergenceSnapshot) {
        self.fb.reset_clip();
        self.fb.clear(self.skin.colors.workspace_bg);

        let w = self.fb.width as i32;
        let h = self.fb.height as i32;

        let menu_rect = Rect::new(0, 0, w, MENU_H);
        let tab_rect = Rect::new(0, MENU_H, w, TAB_H);
        let toolbar_rect = Rect::new(0, TOOLBAR_Y, w, TOOLBAR_H);
        let status_rect = Rect::new(0, h - STATUS_H, w, STATUS_H);
        let timeline_rect = Rect::new(0, h - STATUS_H - TIMELINE_H, w, TIMELINE_H);
        let mid_y = CONTENT_Y;
        let mid_h = (h - CONTENT_Y - TIMELINE_H - STATUS_H).max(16);
        let mut color_h = color_panel_height(LEFT_W).min(mid_h - 70);
        if color_h < 60 {
            color_h = 0;
        }
        let tools_rect = Rect::new(0, mid_y, TOOLS_W, mid_h);
        let palette_rect = Rect::new(TOOLS_W, mid_y, LEFT_W, mid_h - color_h);
        let color_rect = Rect::new(TOOLS_W, mid_y + mid_h - color_h, LEFT_W, color_h);
        let layers_rect = Rect::new(w - RIGHT_W, mid_y, RIGHT_W, mid_h);
        let canvas_rect = Rect::new(CANVAS_X, mid_y, (w - CANVAS_X - RIGHT_W).max(16), mid_h);
        let home_rect = Rect::new(0, TOOLBAR_Y, w, h - TOOLBAR_Y);

        let modal_open = self.new_canvas_modal.open
            || self.export_modal.open
            || self.prefs_modal.open
            || self.tile_dialogs.any_open()
            || self.tilemap_modal.open
            || self.transform_modal.open
            || self.tag_modal.open
            || self.replace_color_modal.open
            || self.pixel_snap_modal.open
            || self.sheet_import.open
            || self.outline_modal.open
            || self.shade_modal.open
            || self.remap_modal.open
            || self.hotkeys_modal.open;
        if modal_open {
            self.menu.open = None;
        }
        self.text_edit.order.clear();
        let blocked = modal_open || self.menu.is_open();
        let editor = self.view == View::Editor;
        let stack_blocks = editor
            && (self
                .stack_preview
                .blocks_canvas(canvas_rect, self.input.mouse_x, self.input.mouse_y)
                || self
                    .mini_preview
                    .blocks_canvas(canvas_rect, self.input.mouse_x, self.input.mouse_y));

        // 1. Canvas viewport
        if editor {
            let mut ui = PixUi {
                buf: &mut self.fb,
                skin: &self.skin,
                input: &self.input,
                focused_input: &mut self.focused_input,
                active_slider: &mut self.active_slider,
                tooltip: None,
                modal_blocking: blocked || stack_blocks,
                start_time: self.start_time,
                text: &mut self.text_edit,
            };

            let canvas_out = show_canvas_view(
                &mut ui,
                canvas_rect,
                &self.shared_state,
                &mut self.tool_ctrl,
                // Hold Alt to pick a color with any tool.
                if self.input.alt { ToolKind::Eyedropper } else { self.active_tool },
                &mut self.text_tool,
                &mut self.viewport,
                &mut self.canvas_cache,
            );
            if canvas_out.used_space_for_pan {
                self.space_used_for_pan = true;
            }
        }

        // Pick the mouse cursor: the tool icon over the canvas, a hand while panning.
        self.cursor_want = if editor
            && !blocked
            && !stack_blocks
            && canvas_rect.contains(self.input.mouse_x, self.input.mouse_y)
        {
            if self.input.space_down || self.input.middle_down {
                CursorKind::Hand
            } else if self.input.alt {
                CursorKind::Eyedropper
            } else {
                CursorKind::for_tool(self.active_tool)
            }
        } else {
            CursorKind::Arrow
        };

        let before_panels = UiConvergenceSnapshot::capture(self);
        let menu_ctx = self.menu_context();
        let sprite_label = self.sprite_label();
        let agents_tab = (self.view == View::Agents || !self.docs.is_empty()).then(|| self.docs.len());

        let mut menu_action = None;
        let mut palette_action: Option<MenuAction> = None;

        let tab_action;
        let mut home_action = None;
        let mut agent_action = None;
        let mut new_sprite = None;
        let mut saved_prefs = None;
        let mut tilemap_msg = None;
        let mut imported_sheet = None;
        let mut snapped_doc = None;
        let mut effect_notice: Option<Result<String, String>> = None;
        let mut saved_hotkeys: Option<crate::prefs::ToolHotkeys> = None;

        // 2. Chrome, panels / home, modals, menu, tooltip
        {
            let mut ui = PixUi {
                buf: &mut self.fb,
                skin: &self.skin,
                input: &self.input,
                focused_input: &mut self.focused_input,
                active_slider: &mut self.active_slider,
                tooltip: None,
                modal_blocking: blocked,
                start_time: self.start_time,
                text: &mut self.text_edit,
            };

            if editor {
                crate::ui::toolbar::show_tool_column(
                    &mut ui,
                    tools_rect,
                    &mut self.active_tool,
                    &self.prefs.tool_hotkeys,
                );
                palette_action = show_palette_panel(&mut ui, palette_rect, &self.shared_state, &mut self.palette_scroll);
                if color_h > 0 {
                    show_color_panel(&mut ui, color_rect, &self.shared_state, &mut self.color_wheel);
                }
                let tiles_h = if self.shared_state.lock().expect("studio state lock").doc.is_tile_layer() {
                    (mid_h * 9 / 20).clamp(0, 190)
                } else {
                    0
                };
                if tiles_h > 0 {
                    crate::ui::tilemap_ui::show_tileset_panel(
                        &mut ui,
                        Rect::new(layers_rect.x, layers_rect.y, layers_rect.w, tiles_h),
                        &self.shared_state,
                        &mut self.tool_ctrl,
                        &mut self.tileset_panel,
                        &mut self.tile_dialogs,
                    );
                }
                show_layers_panel(
                    &mut ui,
                    Rect::new(layers_rect.x, layers_rect.y + tiles_h, layers_rect.w, layers_rect.h - tiles_h),
                    &self.shared_state,
                    &mut self.tool_ctrl,
                    &mut self.new_layer_name,
                    &mut self.layer_error,
                    &mut self.layers_scroll,
                );
                show_toolbar(
                    &mut ui,
                    toolbar_rect,
                    &self.shared_state,
                    &mut self.tool_ctrl,
                    &mut self.active_tool,
                    &mut self.text_tool,
                    &mut self.viewport,
                    &mut self.ui_scale,
                    &mut self.primary_hex_buf,
                    &mut self.last_synced_primary,
                    &mut self.new_canvas_modal,
                    &mut self.export_modal,
                );
                show_timeline_panel(
                    &mut ui,
                    timeline_rect,
                    &self.shared_state,
                    &mut self.tool_ctrl,
                    &mut self.playback,
                    &mut self.timeline_scroll,
                    &mut self.tag_modal,
                    &mut self.audio,
                );
                show_stack_preview(&mut ui, canvas_rect, &self.shared_state, &mut self.stack_preview);
                show_mini_preview(&mut ui, canvas_rect, &self.shared_state, &mut self.mini_preview);
                show_status_bar(
                    &mut ui,
                    status_rect,
                    &self.shared_state,
                    self.active_tool,
                    &self.viewport,
                    &self.mcp_status,
                    self.notice.as_ref(),
                );
            } else if self.view == View::Agents {
                self.agents.refresh(&self.docs);
                agent_action = show_agents(&mut ui, home_rect, &mut self.agents);
            } else {
                home_action = show_home(
                    &mut ui,
                    home_rect,
                    &HomeContext {
                        recent: &self.recent,
                        mcp_status: &self.mcp_status,
                        message: self.notice.as_ref(),
                    },
                );
            }
            let tab_action_now = show_tab_bar(&mut ui, tab_rect, self.view, self.home_tab, &sprite_label, agents_tab);
            tab_action = tab_action_now;

            // Menu sits under modals but over everything else.
            if modal_open {
                ui.modal_blocking = true;
                show_menu_bar(&mut ui, menu_rect, &mut self.menu, &menu_ctx, &self.mod_menu);
                ui.modal_blocking = false;
                new_sprite = show_new_sprite_modal(
                    &mut ui,
                    &self.shared_state,
                    &mut self.tool_ctrl,
                    &mut self.viewport,
                    &mut self.new_canvas_modal,
                );
                show_export_modal(&mut ui, &self.shared_state, &mut self.export_modal);
                crate::ui::transform_modal::show_transform_modal(&mut ui, &self.shared_state, &mut self.tool_ctrl, &mut self.transform_modal);
                crate::ui::tag_modal::show_tag_modal(&mut ui, &self.shared_state, &mut self.tool_ctrl, &mut self.tag_modal);
                crate::ui::replace_color_modal::show_replace_color_modal(&mut ui, &self.shared_state, &mut self.tool_ctrl, &mut self.replace_color_modal);
                snapped_doc = crate::ui::pixel_snap_modal::show_pixel_snap_modal(&mut ui, &mut self.pixel_snap_modal);
                if let Some(res) = show_outline_modal(&mut ui, &self.shared_state, &mut self.outline_modal) {
                    effect_notice = Some(res);
                }
                if let Some(res) = show_shade_modal(&mut ui, &self.shared_state, &mut self.shade_modal) {
                    effect_notice = Some(res);
                }
                if let Some(res) = show_remap_palette_modal(&mut ui, &self.shared_state, &mut self.remap_modal) {
                    effect_notice = Some(res);
                }
                if let Some(hk) = show_hotkeys_modal(&mut ui, &mut self.hotkeys_modal) {
                    saved_hotkeys = Some(hk);
                }
                if let Some(p) = crate::ui::preferences::show_preferences_modal(&mut ui, &mut self.prefs_modal) {
                    saved_prefs = Some(p);
                }
                tilemap_msg = crate::ui::tilemap_ui::show_tilemap_modal(&mut ui, &self.shared_state, &mut self.tool_ctrl, &mut self.tilemap_modal);
                crate::ui::tilemap_ui::show_tile_editor(&mut ui, &self.shared_state, &mut self.tile_dialogs.editor);
                crate::ui::tilemap_ui::show_terrain_modal(&mut ui, &self.shared_state, &mut self.tile_dialogs.terrain);
                crate::ui::tilemap_ui::show_anim_modal(&mut ui, &self.shared_state, &mut self.tile_dialogs.anim);
                imported_sheet = crate::ui::sheet_import_modal::show_sheet_import_modal(&mut ui, &mut self.sheet_import);
            } else {
                ui.modal_blocking = false;
                menu_action = show_menu_bar(&mut ui, menu_rect, &mut self.menu, &menu_ctx, &self.mod_menu);
            }

            ui.draw_tooltip();
        }

        if let Some(m) = tilemap_msg {
            self.set_notice(Ok(m));
        }
        if let Some((doc, msg)) = imported_sheet {
            self.install_imported_sheet(doc, msg);
        }
        if let Some((doc, msg)) = snapped_doc {
            self.install_imported_sheet(doc, msg);
        }
        if let Some(res) = effect_notice {
            self.set_notice(res);
        }
        if let Some(hk) = saved_hotkeys {
            self.prefs.tool_hotkeys = hk;
            if self.persist_prefs {
                self.prefs.save();
            }
            self.set_notice(Ok("Tool hotkeys saved".into()));
        }
        if let Some(p) = saved_prefs {
            self.prefs = p;
            if self.persist_prefs {
                self.prefs.save();
            }
            self.apply_prefs();
            self.set_notice(Ok("Preferences saved".into()));
        }
        if let Some(outcome) = new_sprite {
            self.view = View::Editor;
            if outcome == NewSpriteOutcome::Created {
                self.shared_state.lock().expect("studio state lock").doc.set_fps(self.prefs.default_fps);
                self.current_path = None;
                self.mark_saved();
            }
        }
        if let Some(a) = tab_action {
            match a {
                TabAction::ShowHome => self.view = View::Home,
                TabAction::ShowEditor => self.view = View::Editor,
                TabAction::ShowAgents => self.view = View::Agents,
                TabAction::CloseHome => {
                    self.home_tab = false;
                    self.view = View::Editor;
                }
            }
        }
        if let Some(a) = home_action {
            self.perform_home(a);
        }
        if let Some(AgentAction::OpenCopy(name)) = agent_action {
            self.open_agent_copy(&name);
        }
        if let Some(a) = menu_action {
            self.perform_menu(a);
        }
        if let Some(a) = palette_action {
            self.perform_menu(a);
        }

        if !self.new_canvas_modal.open
            && matches!(self.focused_input, Some("nc_width" | "nc_height" | "nc_bg"))
        {
            self.focused_input = None;
        }
        if !self.export_modal.open && matches!(self.focused_input, Some("exp_cols" | "exp_path")) {
            self.focused_input = None;
        }
        if !self.transform_modal.open && matches!(self.focused_input, Some("tf_angle" | "tf_w" | "tf_h")) {
            self.focused_input = None;
        }
        if !self.tag_modal.open && self.focused_input.is_some_and(crate::ui::tag_modal::TagModalState::owns_input) {
            self.focused_input = None;
        }
        if !self.prefs_modal.open && self.focused_input == Some("pref_port") {
            self.focused_input = None;
        }
        if !self.replace_color_modal.open && self.focused_input.is_some_and(crate::ui::replace_color_modal::ReplaceColorModalState::owns_input) {
            self.focused_input = None;
        }
        if !self.pixel_snap_modal.open && self.focused_input.is_some_and(crate::ui::pixel_snap_modal::PixelSnapModalState::owns_input) {
            self.focused_input = None;
        }
        if !self.sheet_import.open && self.focused_input.is_some_and(crate::ui::sheet_import_modal::SheetImportModalState::owns_input) {
            self.focused_input = None;
        }
        if self.export_modal.mode != ExportMode::SpriteSheet
            && self.focused_input == Some("exp_cols")
        {
            self.focused_input = None;
        }

        // Keyboard focus: Tab moves between inputs; dialogs focus their first field.
        if self.focused_input.is_none() && self.input.key_pressed(SimpleKey::Tab) && modal_open {
            self.text_edit.tab_request = Some(("", self.input.shift));
        }
        self.text_edit.resolve_tab(&mut self.focused_input);
        if self.new_canvas_modal.open && !self.new_was_open {
            if !self.new_canvas_modal.preserve_existing {
                let s = self.prefs.new_sprite_size.to_string();
                self.new_canvas_modal.width_input = s.clone();
                self.new_canvas_modal.height_input = s;
            }
            self.focused_input = Some("nc_width");
            self.text_edit.last_focus = None;
        }
        if self.export_modal.open && !self.export_was_open {
            self.prepare_export_path();
        }
        self.new_was_open = self.new_canvas_modal.open;
        self.export_was_open = self.export_modal.open;

        let after_panels = UiConvergenceSnapshot::capture(self);
        (before_panels, after_panels)
    }

    pub fn render_ui_frame(&mut self, phys_w: u32, phys_h: u32) -> Option<Duration> {
        self.last_phys_size = (phys_w, phys_h);
        if self.persist_prefs {
            if self.applied_scale != 0 && self.ui_scale != self.applied_scale {
                // Changed from the toolbar or View menu: remember it.
                self.prefs.ui_scale = self.ui_scale;
                self.prefs.save();
            }
            let fit = Self::fit_scale(self.prefs.ui_scale, phys_w, phys_h);
            if fit != self.ui_scale {
                self.ui_scale = fit;
                self.viewport.needs_fit = true;
            }
            self.applied_scale = self.ui_scale;
            self.autosave_tick();
        }
        let (logical_w, logical_h) = Self::logical_fb_dims(phys_w, phys_h, self.ui_scale);
        self.fb.resize(logical_w, logical_h);

        self.handle_shortcuts();
        let next_anim = advance_playback(&self.shared_state, &mut self.playback);
        let next_spin = self.stack_preview.advance_spin();
        let next_mini = self.mini_preview.advance_playback(&self.shared_state);
        if self.audio.has_track() {
            let (active_frame, frame_start_secs) = {
                let g = self.shared_state.lock().expect("studio state lock");
                let af = g.doc.active_frame;
                let ms: u64 = (0..af).map(|i| g.doc.frame_duration_ms(i) as u64).sum();
                (af, ms as f64 / 1000.0)
            };
            self.audio.sync(self.playback.playing, active_frame, frame_start_secs);
        }

        let (before_panels, after_panels) = self.render_ui_pass();
        if after_panels != before_panels {
            self.input.end_frame();
            self.input.begin_frame();
            if after_panels.active_tool != before_panels.active_tool {
                self.finish_text_edit();
                self.canvas_cache.clear_interaction();
            }
            if after_panels.ui_scale != before_panels.ui_scale {
                let (new_w, new_h) = Self::logical_fb_dims(phys_w, phys_h, self.ui_scale);
                self.fb.resize(new_w, new_h);
                if let Some((px, py)) = self.last_cursor_phys {
                    let (mx, my) =
                        Self::map_cursor_to_logical(px, py, phys_w, phys_h, self.ui_scale);
                    self.input.mouse_x = mx;
                    self.input.mouse_y = my;
                }
                self.input.prev_mouse_x = self.input.mouse_x;
                self.input.prev_mouse_y = self.input.mouse_y;
            }
            let _ = self.render_ui_pass();
        }

        self.input.end_frame();
        self.input.begin_frame();

        let mut soonest = match (next_spin, next_mini) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if self.playback.playing {
            let anim = next_anim.or_else(|| advance_playback(&self.shared_state, &mut self.playback));
            soonest = match (anim, soonest) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        if let Some(wait) = soonest {
            Some(wait)
        } else if self.focused_input.is_some() {
            Some(Duration::from_millis(250))
        } else if self.view == View::Editor
            && self.shared_state.lock().expect("studio state lock").doc.tileset.as_ref().is_some_and(|t| !t.anims.is_empty())
        {
            // Animated tiles keep ticking.
            Some(Duration::from_millis(50))
        } else if self.has_selection() {
            Some(Duration::from_millis(150))
        } else {
            None
        }
    }

    fn handle_focus_lost(&mut self) {
        self.finish_text_edit();
        if self.tool_ctrl.is_stroke_active() {
            let mut guard = self.shared_state.lock().expect("studio state lock");
            self.tool_ctrl.end_stroke(&mut guard);
        }
        self.canvas_cache.clear_interaction();
        self.modifiers = ModifiersState::empty();
        self.input.ctrl = false;
        self.input.shift = false;
        self.input.alt = false;
        self.input.left_down = false;
        self.input.left_pressed = false;
        self.input.left_released = false;
        self.input.right_down = false;
        self.input.right_pressed = false;
        self.input.middle_down = false;
        self.input.middle_pressed = false;
        self.input.space_down = false;
        self.input.space_pressed = false;
        self.input.space_released = false;
        self.space_used_for_pan = false;
        self.active_slider = None;
        self.focused_input = None;
    }

    fn handle_cursor_moved(&mut self, pos_x: f64, pos_y: f64) {
        self.last_cursor_phys = Some((pos_x, pos_y));
        let (phys_w, phys_h) = self
            .window
            .as_ref()
            .map(|w| {
                let s = w.inner_size();
                (s.width, s.height)
            })
            .unwrap_or(self.last_phys_size);
        let (mx, my) =
            Self::map_cursor_to_logical(pos_x, pos_y, phys_w, phys_h, self.ui_scale);
        self.input.mouse_x = mx;
        self.input.mouse_y = my;
    }

    fn handle_resize(&mut self, width: u32, height: u32) {
        self.last_phys_size = (width, height);
        if let Some(blitter) = self.blitter.as_mut() {
            blitter.resize_surface(width, height);
        }
        if width > 0 && height > 0 {
            if let Some((px, py)) = self.last_cursor_phys {
                let (mx, my) = Self::map_cursor_to_logical(px, py, width, height, self.ui_scale);
                self.input.mouse_x = mx;
                self.input.mouse_y = my;
                self.input.prev_mouse_x = mx;
                self.input.prev_mouse_y = my;
            }
        }
        self.surface_retry_count = 0;
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        if self.view == View::Editor {
            // The user sees the main canvas, so its own edits are not news.
            self.last_seen_main_revision =
                self.shared_state.lock().expect("studio state lock").revision;
        }
        let phys = match self.window.as_ref() {
            Some(window) => window.inner_size(),
            None => return,
        };
        if phys.width == 0 || phys.height == 0 {
            return;
        }

        let next_wake = self.render_ui_frame(phys.width, phys.height);
        self.apply_cursor(event_loop);
        if self.exit_requested {
            event_loop.exit();
            return;
        }
        let title = format!("{} — Pivxel", self.sprite_label());
        if title != self.window_title {
            if let Some(win) = self.window.as_ref() {
                win.set_title(&title);
            }
            self.window_title = title;
        }

        // Present nearest-neighbor framebuffer to GPU surface
        let outcome = self.blitter.as_mut().map(|b| b.present(&self.fb));
        match outcome {
            Some(PresentOutcome::Presented) | Some(PresentOutcome::Error) | None => {
                self.surface_retry_count = 0;
            }
            Some(PresentOutcome::SurfaceLostOrOutdated) => {
                if self.surface_retry_count < 2 {
                    self.surface_retry_count += 1;
                    self.request_redraw();
                }
            }
        }

        // Schedule next wakeup if animating or blinking text caret
        if let Some(delay) = next_wake {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + delay));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    /// Show the cursor picked by the last UI pass, scaled to match the UI pixels.
    fn apply_cursor(&mut self, event_loop: &ActiveEventLoop) {
        let scale = self.ui_scale.max(2);
        let key = (self.cursor_want, scale);
        if self.cursor_applied == Some(key) {
            return;
        }
        let Some(window) = self.window.as_ref() else { return };
        if !self.cursor_cache.contains_key(&key) {
            let Some((rgba, w, h, (hx, hy))) = cursor_rgba(key.0, scale) else { return };
            match CustomCursor::from_rgba(rgba, w as u16, h as u16, hx as u16, hy as u16) {
                Ok(src) => {
                    let cursor = event_loop.create_custom_cursor(src);
                    self.cursor_cache.insert(key, cursor);
                }
                Err(_) => return,
            }
        }
        if let Some(cursor) = self.cursor_cache.get(&key) {
            window.set_cursor(cursor.clone());
            self.cursor_applied = Some(key);
        }
    }

    fn request_redraw(&self) {
        if let Some(win) = self.window.as_ref() {
            win.request_redraw();
        }
    }
}

impl ApplicationHandler<PivxelEvent> for PivxelApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        self.reload_mods(false);

        let icon = window_icon_rgba()
            .ok()
            .and_then(|(w, h, rgba)| Icon::from_rgba(rgba, w, h).ok());

        let mut attrs = Window::default_attributes()
            .with_title("Pivxel â Pixel Art Studio")
            .with_inner_size(LogicalSize::new(1200.0, 760.0))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0));
        if let Some(ic) = icon {
            // On Windows the taskbar uses the big icon, which with_window_icon
            // does not set, so give it the same (possibly seasonal) image.
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowAttributesExtWindows;
                attrs = attrs.with_taskbar_icon(Some(ic.clone()));
            }
            attrs = attrs.with_window_icon(Some(ic));
        }

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create Pivxel window"),
        );

        let phys = window.inner_size();
        self.last_phys_size = (phys.width, phys.height);
        let (fb_w, fb_h) = Self::logical_fb_dims(phys.width, phys.height, self.ui_scale);
        self.fb.resize(fb_w, fb_h);

        let blitter = WgpuBlitter::new(window.clone(), fb_w, fb_h)
            .expect("Failed to initialize Pivxel pixel renderer");

        self.window = Some(window);
        self.blitter = Some(blitter);
        self.request_redraw();
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: PivxelEvent) {
        match event {
            PivxelEvent::Repaint => {
                // Agent calls on other documents repaint too; only a change to the
                // main canvas pulls the user to the editor.
                let revision = self.shared_state.lock().expect("studio state lock").revision;
                if main_canvas_changed(self.last_seen_main_revision, revision) {
                    self.view = View::Editor;
                }
                self.last_seen_main_revision = revision;
                self.request_redraw();
            }
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. })
            && (self.playback.playing || self.focused_input.is_some() || self.has_selection())
        {
            self.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                if self.confirm_discard() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(new_size) => {
                self.handle_resize(new_size.width, new_size.height);
                self.request_redraw();
            }
            WindowEvent::Focused(false) => {
                self.handle_focus_lost();
                self.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                self.input.alt = self.modifiers.alt_key();
                self.input.ctrl =
                    self.modifiers.control_key() || self.modifiers.super_key();
                self.input.shift = self.modifiers.shift_key();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.handle_cursor_moved(position.x, position.y);
                self.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        if pressed && !self.input.left_down {
                            self.input.left_pressed = true;
                        } else if !pressed && self.input.left_down {
                            self.input.left_released = true;
                        }
                        self.input.left_down = pressed;
                    }
                    MouseButton::Right => {
                        if pressed && !self.input.right_down {
                            self.input.right_pressed = true;
                        }
                        self.input.right_down = pressed;
                    }
                    MouseButton::Middle => {
                        if pressed && !self.input.middle_down {
                            self.input.middle_pressed = true;
                        }
                        self.input.middle_down = pressed;
                    }
                    _ => {}
                }
                self.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) / 32.0,
                };
                self.input.scroll_y += dy;
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                match &event.logical_key {
                    Key::Named(NamedKey::Space) => {
                        if pressed && !self.input.space_down {
                            self.input.space_pressed = true;
                            self.input.keys_pressed.push(SimpleKey::Space);
                        } else if !pressed && self.input.space_down {
                            self.input.space_released = true;
                        }
                        self.input.space_down = pressed;
                        if pressed && self.focused_input.is_some() {
                            self.input.typed_chars.push(' ');
                        }
                    }
                    Key::Named(NamedKey::Backspace) if pressed => {
                        self.input.keys_pressed.push(SimpleKey::Backspace);
                    }
                    Key::Named(NamedKey::Enter) if pressed => {
                        self.input.keys_pressed.push(SimpleKey::Enter);
                    }
                    Key::Named(NamedKey::Escape) if pressed => {
                        self.input.keys_pressed.push(SimpleKey::Escape);
                    }
                    Key::Named(named) if pressed => {
                        let k = match named {
                            NamedKey::Tab => Some(SimpleKey::Tab),
                            NamedKey::Delete => Some(SimpleKey::Delete),
                            NamedKey::ArrowLeft => Some(SimpleKey::Left),
                            NamedKey::ArrowRight => Some(SimpleKey::Right),
                            NamedKey::ArrowUp => Some(SimpleKey::Up),
                            NamedKey::ArrowDown => Some(SimpleKey::Down),
                            NamedKey::Home => Some(SimpleKey::Home),
                            NamedKey::End => Some(SimpleKey::End),
                            _ => None,
                        };
                        if let Some(k) = k {
                            self.input.keys_pressed.push(k);
                        }
                    }
                    Key::Character(s) if pressed => {
                        for ch in s.chars() {
                            // Some platforms report Ctrl+letter as a control code; map it back.
                            let ch = if (ch as u32) >= 1 && (ch as u32) <= 26 { (b'a' + ch as u8 - 1) as char } else { ch };
                            self.input.keys_pressed.push(SimpleKey::Char(ch));
                            if !self.input.ctrl {
                                self.input.typed_chars.push(ch);
                            }
                        }
                    }
                    _ => {}
                }
                self.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if !self.new_canvas_modal.open && !self.export_modal.open && self.confirm_discard() {
                    self.open_path_unchecked(&path);
                }
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
            }
            _ => {}
        }
    }
}

/// Whether an MCP repaint touched the main canvas (as opposed to another document).
fn main_canvas_changed(last_seen: u64, current: u64) -> bool {
    last_seen != current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_canvas_changed_only_when_revision_moves() {
        assert!(!main_canvas_changed(5, 5));
        assert!(main_canvas_changed(5, 6));
    }
    use crate::canvas::StudioState;

    fn make_test_app() -> PivxelApp {
        let state = StudioState::new_shared();
        PivxelApp::new(state, McpStatus::Off, None)
    }

    fn fb_pixel(app: &PivxelApp, x: i32, y: i32) -> RgbaColor {
        let fb = app.framebuffer();
        let idx = ((y as u32 * fb.width + x as u32) * 4) as usize;
        RgbaColor::new(
            fb.pixels[idx],
            fb.pixels[idx + 1],
            fb.pixels[idx + 2],
            fb.pixels[idx + 3],
        )
    }

    fn canvas_center_logical(app: &PivxelApp) -> (i32, i32) {
        let fb = app.framebuffer();
        let w = fb.width as i32;
        let h = fb.height as i32;
        let mid_h = (h - CONTENT_Y - TIMELINE_H - STATUS_H).max(16);
        let canvas_w = (w - CANVAS_X - RIGHT_W).max(16);
        (CANVAS_X + canvas_w / 2, CONTENT_Y + mid_h / 2)
    }

    #[test]
    fn keyboard_tool_switch_mid_drag_commits_stroke() {
        let mut app = make_test_app();
        let red = RgbaColor::rgb(230, 50, 40);
        {
            let mut guard = app.shared_state.lock().unwrap();
            guard.primary_color = red;
        }
        // Initial frame to establish viewport fit
        app.render_ui_frame(1200, 760);

        let (cx, cy) = canvas_center_logical(&app);
        app.input_mut().mouse_x = cx;
        app.input_mut().mouse_y = cy;
        app.input_mut().left_pressed = true;
        app.input_mut().left_down = true;
        app.render_ui_frame(1200, 760);

        assert!(app.tool_ctrl.is_stroke_active());

        // Switch tool mid-drag with 'i' (Eyedropper)
        app.input_mut().keys_pressed.push(SimpleKey::Char('i'));
        app.render_ui_frame(1200, 760);

        assert_eq!(app.active_tool, ToolKind::Eyedropper);
        assert!(!app.tool_ctrl.is_stroke_active());
        assert!(app.shared_state.lock().unwrap().history.can_undo());
    }

    #[test]
    fn focus_loss_commits_active_stroke_and_clears_held_inputs() {
        let mut app = make_test_app();
        app.render_ui_frame(1200, 760);

        let (cx, cy) = canvas_center_logical(&app);
        app.input_mut().mouse_x = cx;
        app.input_mut().mouse_y = cy;
        app.input_mut().left_pressed = true;
        app.input_mut().left_down = true;
        app.render_ui_frame(1200, 760);
        assert!(app.tool_ctrl.is_stroke_active());

        // Simulate held modifiers/buttons/space/focus when window loses focus
        app.input_mut().ctrl = true;
        app.input_mut().shift = true;
        app.input_mut().right_down = true;
        app.input_mut().middle_down = true;
        app.input_mut().space_down = true;
        app.focused_input = Some("primary_hex");
        app.active_slider = Some("timeline_fps");

        app.handle_focus_lost();

        assert!(!app.tool_ctrl.is_stroke_active());
        assert!(app.shared_state.lock().unwrap().history.can_undo());
        assert!(!app.input.ctrl);
        assert!(!app.input.shift);
        assert!(!app.input.left_down);
        assert!(!app.input.right_down);
        assert!(!app.input.middle_down);
        assert!(!app.input.space_down);
        assert!(app.focused_input.is_none());
        assert!(app.active_slider.is_none());
    }

    #[test]
    fn cursor_mapping_clamped_dims_and_resize_avoids_fake_drag_delta() {
        let mut app = make_test_app();
        // Window smaller than 320 * 2 = 640 wide and 200 * 2 = 400 tall
        app.handle_resize(400, 300);
        // Center of 400x300 physical window should map to center of clamped 320x200 fb: (160, 100)
        app.handle_cursor_moved(200.0, 150.0);
        assert_eq!((app.input.mouse_x, app.input.mouse_y), (160, 100));

        // Resize to 800x600 (ui_scale=2 -> fb 400x300) without moving pointer -> remaps to (100, 75) and drag_delta == (0, 0)
        app.handle_resize(800, 600);
        assert_eq!((app.input.mouse_x, app.input.mouse_y), (100, 75));
        assert_eq!(app.input.drag_delta(), (0, 0));
    }

    #[test]
    fn render_ui_frame_converges_toolbar_undo_and_ui_scale_on_same_frame() {
        let mut app = make_test_app();
        let red = RgbaColor::rgb(240, 20, 40);
        {
            let mut guard = app.shared_state.lock().unwrap();
            guard.primary_color = red;
        }
        app.render_ui_frame(1200, 760);

        // Draw a tap pixel at canvas center (sample +2,+2 inside cell to avoid 1px hover reticle border)
        let (cx, cy) = canvas_center_logical(&app);
        app.input_mut().mouse_x = cx + 2;
        app.input_mut().mouse_y = cy + 2;
        app.input_mut().left_pressed = true;
        app.input_mut().left_down = false;
        app.input_mut().left_released = true;
        app.render_ui_frame(1200, 760);
        assert_eq!(fb_pixel(&app, cx + 2, cy + 2), red);

        // Click Undo button in toolbar (x = 89..106; the tools live in the left column now)
        app.input_mut().mouse_x = 97;
        app.input_mut().mouse_y = TOOLBAR_Y + 12;
        app.input_mut().left_pressed = true;
        app.input_mut().left_down = false;
        app.render_ui_frame(1200, 760);

        // Convergence Pass 2 updated the canvas framebuffer on the same frame!
        assert_ne!(fb_pixel(&app, cx + 2, cy + 2), red);
        assert_eq!(app.shared_state.lock().unwrap().revision, 2);

        // Click "UI 2x" button in toolbar (x = 374..407)
        app.handle_cursor_moved(390.0 * 2.0, (TOOLBAR_Y as f64 + 12.0) * 2.0);
        app.input_mut().left_pressed = true;
        app.input_mut().left_down = false;
        app.render_ui_frame(1200, 760);

        assert_eq!(app.ui_scale, 1);
        assert_eq!(app.framebuffer().width, 1200);
        assert_eq!(app.framebuffer().height, 760);
        assert_eq!((app.input.mouse_x, app.input.mouse_y), (780, (TOOLBAR_Y + 12) * 2));
        assert_eq!(app.input.drag_delta(), (0, 0));
    }

    #[test]
    fn convergence_snapshot_detects_export_path_input_and_sanitizes_modal_focus() {
        let mut app = make_test_app();
        app.export_modal.open = true;
        app.export_modal.status = None;
        let snap1 = UiConvergenceSnapshot::capture(&app);
        app.export_modal.path_input = "picked/custom_sprite.png".to_string();
        let snap2 = UiConvergenceSnapshot::capture(&app);
        assert_ne!(snap1, snap2);
        assert_eq!(snap2.export_path_input, "picked/custom_sprite.png");

        // Closing modal / switching away from SpriteSheet clears modal-scoped focused_input
        app.focused_input = Some("exp_cols");
        app.export_modal.mode = ExportMode::SingleFrame;
        app.render_ui_frame(1200, 760);
        assert!(app.focused_input.is_none());

        app.export_modal.open = false;
        app.focused_input = Some("exp_path");
        app.render_ui_frame(1200, 760);
        assert!(app.focused_input.is_none());

        app.new_canvas_modal.open = false;
        app.focused_input = Some("nc_width");
        app.render_ui_frame(1200, 760);
        assert!(app.focused_input.is_none());
    }
}
