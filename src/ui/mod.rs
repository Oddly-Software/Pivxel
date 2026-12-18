pub mod agents;
pub mod canvas_view;
pub mod color_wheel;
pub mod cursors;
pub mod export_modal;
pub mod font;
pub mod home;
pub mod layers_panel;
pub mod menu_bar;
pub mod new_sprite;
pub mod palette_panel;
pub mod pixui;
pub mod preferences;
pub mod renderer;
pub mod skin;
pub mod status_bar;
pub mod tag_modal;
pub mod tilemap_ui;
pub mod timeline_panel;
pub mod toolbar;
pub mod transform_modal;
pub mod replace_color_modal;
pub mod sheet_import_modal;
pub mod pixel_snap_modal;
pub mod stack_preview;
pub mod mini_preview;
pub mod effects_modal;
pub mod hotkeys_modal;

use std::time::Instant;

use crate::canvas::ToolKind;

/// Window layout in logical (UI-scaled) pixels.
pub mod layout {
    pub const MENU_H: i32 = 13;
    pub const TAB_H: i32 = 15;
    pub const TOOLBAR_H: i32 = 24;
    pub const STATUS_H: i32 = 16;
    pub const TIMELINE_H: i32 = 36;
    /// Vertical tool strip at the far left.
    pub const TOOLS_W: i32 = 22;
    pub const LEFT_W: i32 = 100;
    pub const RIGHT_W: i32 = 108;
    /// Left edge of the canvas viewport (tool strip + palette column).
    pub const CANVAS_X: i32 = TOOLS_W + LEFT_W;
    /// Top of the tool bar (below menu + tabs).
    pub const TOOLBAR_Y: i32 = MENU_H + TAB_H;
    /// Top of the canvas / side panels.
    pub const CONTENT_Y: i32 = TOOLBAR_Y + TOOLBAR_H;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Debug)]
pub struct CanvasViewportState {
    pub pan: Vec2,
    pub zoom: f32,
    pub show_grid: bool,
    /// Show the previous (red) and next (blue) frames faintly behind this one.
    pub onion_skin: bool,
    pub hovered_pixel: Option<(i32, i32)>,
    pub needs_fit: bool,
    /// Checkerboard, grid and onion colors from Preferences.
    pub look: crate::prefs::CanvasLook,
}

impl Default for CanvasViewportState {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 8.0,
            show_grid: true,
            onion_skin: false,
            hovered_pixel: None,
            needs_fit: true,
            look: crate::prefs::CanvasLook::default(),
        }
    }
}

impl CanvasViewportState {
    pub fn reset_view(&mut self) {
        self.pan = Vec2::ZERO;
        self.needs_fit = true;
    }

    pub fn fit_to_rect(&mut self, panel_size: Vec2, canvas_w: u32, canvas_h: u32) {
        let margin = 24.0;
        let avail_w = (panel_size.x - margin).max(16.0);
        let avail_h = (panel_size.y - margin).max(16.0);
        let scale_x = avail_w / (canvas_w.max(1) as f32);
        let scale_y = avail_h / (canvas_h.max(1) as f32);
        let fit = scale_x.min(scale_y).floor().clamp(1.0, 64.0);
        self.zoom = fit;
        self.pan = Vec2::ZERO;
        self.needs_fit = false;
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlaybackState {
    pub playing: bool,
    pub last_tick: Option<Instant>,
    pub accumulator_secs: f64,
}

impl PlaybackState {
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        if playing {
            self.last_tick = Some(Instant::now());
            self.accumulator_secs = 0.0;
        } else {
            self.last_tick = None;
            self.accumulator_secs = 0.0;
        }
    }

    pub fn toggle(&mut self) {
        self.set_playing(!self.playing);
    }
}

#[derive(Clone, Debug)]
pub struct NewCanvasModalState {
    pub open: bool,
    pub width_input: String,
    pub height_input: String,
    pub bg_hex_input: String,
    pub preserve_existing: bool,
    pub error: Option<String>,
    pub color_mode: crate::canvas::ColorMode,
    pub background: BackgroundChoice,
    pub advanced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundChoice {
    Transparent,
    White,
    Black,
    Custom,
}

impl Default for NewCanvasModalState {
    fn default() -> Self {
        Self {
            open: false,
            width_input: "32".to_string(),
            height_input: "32".to_string(),
            bg_hex_input: "transparent".to_string(),
            preserve_existing: false,
            error: None,
            color_mode: crate::canvas::ColorMode::Rgba,
            background: BackgroundChoice::Transparent,
            advanced: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportMode {
    SingleFrame,
    SpriteSheet,
    Gif,
    Cursor,
    /// Tileset PNG + Tiled .tmj map.
    Tilemap,
    /// 2.5D Sprite Stack turntable (PNG sheet or spinning GIF).
    Stack,
}

#[derive(Clone, Debug)]
pub struct ExportModalState {
    pub open: bool,
    pub mode: ExportMode,
    pub scale: u32,
    pub columns_input: String,
    pub path_input: String,
    /// Cursor click point in sprite pixels, as "x,y".
    pub hotspot_input: String,
    /// Turntable angle count for Stack export (e.g. 8, 16, 24, 32).
    pub stack_angles: u32,
    /// Vertical thickness per layer in Stack export (1..=4).
    pub stack_step: u32,
    /// Depth shading on lower slices in Stack export.
    pub stack_shade: bool,
    /// RotSprite crisp rotation in Stack export.
    pub stack_rotsprite: bool,
    /// True = export spinning GIF; false = export PNG turntable sprite sheet.
    pub stack_as_gif: bool,
    pub status: Option<Result<String, String>>,
}

impl Default for ExportModalState {
    fn default() -> Self {
        Self {
            open: false,
            mode: ExportMode::SingleFrame,
            scale: 4,
            columns_input: String::new(),
            path_input: "sprite.png".to_string(),
            hotspot_input: "0,0".to_string(),
            stack_angles: 16,
            stack_step: 1,
            stack_shade: true,
            stack_rotsprite: true,
            stack_as_gif: true,
            status: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpStatus {
    Listening(u16),
    Off,
    Unavailable(String),
}

pub fn tool_label(tool: ToolKind) -> &'static str {
    match tool {
        ToolKind::Pencil => "Pencil",
        ToolKind::Eraser => "Eraser",
        ToolKind::Eyedropper => "Eyedropper",
        ToolKind::BucketFill => "Bucket",
        ToolKind::Line => "Line",
        ToolKind::Rect => "Rectangle",
        ToolKind::Ellipse => "Ellipse",
        ToolKind::Select => "Select",
        ToolKind::Move => "Move",
        ToolKind::Shade => "Shade",
        ToolKind::MagicWand => "Magic Wand",
        ToolKind::Lasso => "Lasso",
        ToolKind::Gradient => "Gradient",
        ToolKind::Text => "Text",
    }
}
