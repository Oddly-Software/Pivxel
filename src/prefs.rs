//! App-wide preferences (Edit → Preferences), saved as JSON next to the
//! recent-files list. Per-sprite settings live in the `.pivxel` file instead.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::canvas::{RgbaColor, ToolKind};
use crate::mcp::DEFAULT_MCP_PORT;
use crate::project::config_dir;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridStrength {
    Faint,
    Normal,
    Strong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Checkerboard {
    Light,
    Dark,
    HighContrast,
}

/// Onion-skin tints for the previous / next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnionColors {
    RedBlue,
    /// Readable with red-green and blue-yellow color blindness.
    OrangeTeal,
    MagentaGreen,
}

/// UI color theme for panels, buttons, and workspace chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeKind {
    #[default]
    RetroPlum,
    Midnight,
    Slate,
    Parchment,
    Forest,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 5] = [
        ThemeKind::RetroPlum,
        ThemeKind::Midnight,
        ThemeKind::Slate,
        ThemeKind::Parchment,
        ThemeKind::Forest,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::RetroPlum => "Plum",
            ThemeKind::Midnight => "Midnight",
            ThemeKind::Slate => "Slate",
            ThemeKind::Parchment => "Light",
            ThemeKind::Forest => "Forest",
        }
    }
}

/// A single keybinding for a drawing tool (e.g. `B` or `Shift+G`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolKey {
    pub key: char,
    #[serde(default)]
    pub shift: bool,
}

impl ToolKey {
    pub const fn new(key: char, shift: bool) -> Self {
        Self { key, shift }
    }

    pub fn label(self) -> String {
        let ch = self.key.to_ascii_uppercase();
        if self.shift {
            format!("Shift+{}", ch)
        } else {
            ch.to_string()
        }
    }
}

/// Customizable hotkeys for every drawing tool, saved in `preferences.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolHotkeys {
    pub pencil: Option<ToolKey>,
    pub eraser: Option<ToolKey>,
    pub shade: Option<ToolKey>,
    pub bucket: Option<ToolKey>,
    pub eyedropper: Option<ToolKey>,
    pub line: Option<ToolKey>,
    pub rect: Option<ToolKey>,
    pub ellipse: Option<ToolKey>,
    pub gradient: Option<ToolKey>,
    pub select: Option<ToolKey>,
    pub move_tool: Option<ToolKey>,
    pub magic_wand: Option<ToolKey>,
    pub lasso: Option<ToolKey>,
    pub text: Option<ToolKey>,
}

impl Default for ToolHotkeys {
    fn default() -> Self {
        Self {
            pencil: Some(ToolKey::new('b', false)),
            eraser: Some(ToolKey::new('e', false)),
            shade: Some(ToolKey::new('d', false)),
            bucket: Some(ToolKey::new('g', false)),
            eyedropper: Some(ToolKey::new('i', false)),
            line: Some(ToolKey::new('l', false)),
            rect: Some(ToolKey::new('u', false)),
            ellipse: Some(ToolKey::new('o', false)),
            gradient: Some(ToolKey::new('g', true)),
            select: Some(ToolKey::new('m', false)),
            move_tool: Some(ToolKey::new('v', false)),
            magic_wand: Some(ToolKey::new('w', false)),
            lasso: Some(ToolKey::new('q', false)),
            text: Some(ToolKey::new('t', false)),
        }
    }
}

impl ToolHotkeys {
    pub const ALL_TOOLS: [ToolKind; 14] = [
        ToolKind::Pencil,
        ToolKind::Eraser,
        ToolKind::Shade,
        ToolKind::BucketFill,
        ToolKind::Eyedropper,
        ToolKind::Line,
        ToolKind::Rect,
        ToolKind::Ellipse,
        ToolKind::Gradient,
        ToolKind::Select,
        ToolKind::Move,
        ToolKind::MagicWand,
        ToolKind::Lasso,
        ToolKind::Text,
    ];

    pub fn get(&self, tool: ToolKind) -> Option<ToolKey> {
        match tool {
            ToolKind::Pencil => self.pencil,
            ToolKind::Eraser => self.eraser,
            ToolKind::Shade => self.shade,
            ToolKind::BucketFill => self.bucket,
            ToolKind::Eyedropper => self.eyedropper,
            ToolKind::Line => self.line,
            ToolKind::Rect => self.rect,
            ToolKind::Ellipse => self.ellipse,
            ToolKind::Gradient => self.gradient,
            ToolKind::Select => self.select,
            ToolKind::Move => self.move_tool,
            ToolKind::MagicWand => self.magic_wand,
            ToolKind::Lasso => self.lasso,
            ToolKind::Text => self.text,
        }
    }

    fn slot_mut(&mut self, tool: ToolKind) -> &mut Option<ToolKey> {
        match tool {
            ToolKind::Pencil => &mut self.pencil,
            ToolKind::Eraser => &mut self.eraser,
            ToolKind::Shade => &mut self.shade,
            ToolKind::BucketFill => &mut self.bucket,
            ToolKind::Eyedropper => &mut self.eyedropper,
            ToolKind::Line => &mut self.line,
            ToolKind::Rect => &mut self.rect,
            ToolKind::Ellipse => &mut self.ellipse,
            ToolKind::Gradient => &mut self.gradient,
            ToolKind::Select => &mut self.select,
            ToolKind::Move => &mut self.move_tool,
            ToolKind::MagicWand => &mut self.magic_wand,
            ToolKind::Lasso => &mut self.lasso,
            ToolKind::Text => &mut self.text,
        }
    }

    /// Assign `bind` to `tool`, clearing any other tool that used the same key.
    pub fn set(&mut self, tool: ToolKind, bind: Option<ToolKey>) {
        let normalized = bind.map(|b| ToolKey::new(b.key.to_ascii_lowercase(), b.shift));
        if let Some(target) = normalized {
            for other in Self::ALL_TOOLS {
                if other != tool && self.get(other) == Some(target) {
                    *self.slot_mut(other) = None;
                }
            }
        }
        *self.slot_mut(tool) = normalized;
    }

    pub fn label(&self, tool: ToolKind) -> String {
        self.get(tool)
            .map(|k| k.label())
            .unwrap_or_else(|| "None".to_string())
    }

    /// Resolve a pressed character + Shift state to a tool.
    pub fn tool_for(&self, ch: char, shift: bool) -> Option<ToolKind> {
        let lower = ch.to_ascii_lowercase();
        let exact = ToolKey::new(lower, shift);
        for tool in Self::ALL_TOOLS {
            if self.get(tool) == Some(exact) {
                return Some(tool);
            }
        }
        if shift {
            let plain = ToolKey::new(lower, false);
            for tool in Self::ALL_TOOLS {
                if self.get(tool) == Some(plain) {
                    return Some(tool);
                }
            }
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub ui_scale: u32,
    pub theme: ThemeKind,
    pub grid: GridStrength,
    pub checkerboard: Checkerboard,
    pub onion: OnionColors,
    pub new_sprite_size: u32,
    pub default_fps: u32,
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    /// 0 = off. Only saves sprites that already have a project file.
    pub autosave_minutes: u32,
    /// Allow Fit Frames to Audio to exceed the 1,000-frame safety cap.
    pub unlimited_audio_frames: bool,
    /// Custom tool hotkeys.
    pub tool_hotkeys: ToolHotkeys,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            ui_scale: 2,
            theme: ThemeKind::RetroPlum,
            grid: GridStrength::Normal,
            checkerboard: Checkerboard::Light,
            onion: OnionColors::RedBlue,
            new_sprite_size: 32,
            default_fps: 8,
            mcp_enabled: true,
            mcp_port: DEFAULT_MCP_PORT,
            autosave_minutes: 0,
            unlimited_audio_frames: false,
            tool_hotkeys: ToolHotkeys::default(),
        }
    }
}

/// Colors the canvas view draws with, derived from the preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasLook {
    pub checker_light: RgbaColor,
    pub checker_dark: RgbaColor,
    pub grid: RgbaColor,
    pub onion_prev: (u8, u8, u8),
    pub onion_next: (u8, u8, u8),
}

impl Default for CanvasLook {
    fn default() -> Self {
        Preferences::default().canvas_look()
    }
}

impl Preferences {
    fn path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("preferences.json"))
    }

    pub fn load() -> Self {
        let mut p: Self = Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        p.sanitize();
        p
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

    pub fn sanitize(&mut self) {
        self.ui_scale = self.ui_scale.clamp(1, 4);
        self.new_sprite_size = self.new_sprite_size.clamp(1, 512);
        self.default_fps = self.default_fps.clamp(1, 24);
        if self.mcp_port == 0 {
            self.mcp_port = DEFAULT_MCP_PORT;
        }
        self.autosave_minutes = self.autosave_minutes.min(60);
    }

    pub fn canvas_look(&self) -> CanvasLook {
        let (checker_light, checker_dark) = match self.checkerboard {
            Checkerboard::Light => (RgbaColor::new(192, 188, 200, 255), RgbaColor::new(144, 140, 154, 255)),
            Checkerboard::Dark => (RgbaColor::new(70, 66, 82, 255), RgbaColor::new(48, 45, 58, 255)),
            Checkerboard::HighContrast => (RgbaColor::new(240, 240, 240, 255), RgbaColor::new(110, 110, 110, 255)),
        };
        let grid = match self.grid {
            GridStrength::Faint => RgbaColor::new(30, 28, 38, 45),
            GridStrength::Normal => RgbaColor::new(30, 28, 38, 95),
            GridStrength::Strong => RgbaColor::new(20, 18, 26, 170),
        };
        let (onion_prev, onion_next) = match self.onion {
            OnionColors::RedBlue => ((255, 70, 100), (60, 150, 255)),
            OnionColors::OrangeTeal => ((255, 150, 30), (0, 190, 190)),
            OnionColors::MagentaGreen => ((230, 60, 220), (60, 210, 90)),
        };
        CanvasLook { checker_light, checker_dark, grid, onion_prev, onion_next }
    }
}
