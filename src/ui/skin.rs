use crate::canvas::RgbaColor;
use crate::prefs::ThemeKind;

// Warm retro Aseprite-inspired pixel-art studio palette
pub const COL_WORKSPACE_BG: RgbaColor = RgbaColor::new(28, 25, 36, 255);
pub const COL_OUTLINE: RgbaColor = RgbaColor::new(16, 13, 22, 255);

pub const COL_PANEL_FACE: RgbaColor = RgbaColor::new(56, 51, 68, 255);
pub const COL_PANEL_HI: RgbaColor = RgbaColor::new(82, 75, 98, 255);
pub const COL_PANEL_SH: RgbaColor = RgbaColor::new(37, 33, 46, 255);

pub const COL_WELL_BG: RgbaColor = RgbaColor::new(34, 30, 44, 255);
pub const COL_WELL_HI: RgbaColor = RgbaColor::new(72, 66, 88, 255);
pub const COL_WELL_SH: RgbaColor = RgbaColor::new(22, 19, 29, 255);

pub const COL_BTN_FACE: RgbaColor = RgbaColor::new(71, 65, 86, 255);
pub const COL_BTN_HI: RgbaColor = RgbaColor::new(104, 96, 124, 255);
pub const COL_BTN_SH: RgbaColor = RgbaColor::new(44, 40, 56, 255);

pub const COL_BTN_HOVER_FACE: RgbaColor = RgbaColor::new(86, 79, 104, 255);
pub const COL_BTN_HOVER_HI: RgbaColor = RgbaColor::new(124, 115, 146, 255);

pub const COL_BTN_ACTIVE_FACE: RgbaColor = RgbaColor::new(186, 132, 42, 255);
pub const COL_BTN_ACTIVE_HI: RgbaColor = RgbaColor::new(244, 198, 92, 255);
pub const COL_BTN_ACTIVE_SH: RgbaColor = RgbaColor::new(122, 78, 22, 255);

pub const COL_BTN_DISABLED_FACE: RgbaColor = RgbaColor::new(47, 43, 57, 255);
pub const COL_BTN_DISABLED_TEXT: RgbaColor = RgbaColor::new(108, 102, 122, 255);

pub const COL_TITLEBAR_BG: RgbaColor = RgbaColor::new(98, 72, 138, 255);
pub const COL_TITLEBAR_HI: RgbaColor = RgbaColor::new(134, 104, 178, 255);
pub const COL_TITLEBAR_SH: RgbaColor = RgbaColor::new(62, 44, 92, 255);

pub const COL_TEXT: RgbaColor = RgbaColor::new(236, 232, 244, 255);
pub const COL_TEXT_DIM: RgbaColor = RgbaColor::new(160, 154, 176, 255);
pub const COL_TEXT_DARK: RgbaColor = RgbaColor::new(24, 20, 32, 255);
pub const COL_TEXT_SHADOW: RgbaColor = RgbaColor::new(20, 17, 28, 255);
/// Text selection highlight in inputs.
pub const COL_SELECTION: RgbaColor = RgbaColor::new(98, 72, 138, 255);

pub const COL_ACCENT_GOLD: RgbaColor = RgbaColor::new(244, 180, 27, 255);
pub const COL_STATUS_OK: RgbaColor = RgbaColor::new(118, 214, 124, 255);
pub const COL_STATUS_WARN: RgbaColor = RgbaColor::new(240, 166, 78, 255);
pub const COL_STATUS_ERR: RgbaColor = RgbaColor::new(236, 98, 108, 255);

pub const COL_TOOLTIP_BG: RgbaColor = RgbaColor::new(248, 236, 188, 255);
pub const COL_TOOLTIP_BORDER: RgbaColor = RgbaColor::new(44, 34, 24, 255);

/// Complete semantic color palette for a UI theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    pub workspace_bg: RgbaColor,
    pub outline: RgbaColor,
    pub panel_face: RgbaColor,
    pub panel_hi: RgbaColor,
    pub panel_sh: RgbaColor,
    pub well_bg: RgbaColor,
    pub well_hi: RgbaColor,
    pub well_sh: RgbaColor,
    pub btn_face: RgbaColor,
    pub btn_hi: RgbaColor,
    pub btn_sh: RgbaColor,
    pub btn_hover_face: RgbaColor,
    pub btn_hover_hi: RgbaColor,
    pub btn_active_face: RgbaColor,
    pub btn_active_hi: RgbaColor,
    pub btn_active_sh: RgbaColor,
    pub btn_disabled_face: RgbaColor,
    pub btn_disabled_text: RgbaColor,
    pub titlebar_bg: RgbaColor,
    pub titlebar_hi: RgbaColor,
    pub titlebar_sh: RgbaColor,
    pub text: RgbaColor,
    pub text_dim: RgbaColor,
    pub text_dark: RgbaColor,
    pub text_shadow: RgbaColor,
    pub selection: RgbaColor,
    pub accent: RgbaColor,
    pub status_ok: RgbaColor,
    pub status_warn: RgbaColor,
    pub status_err: RgbaColor,
    pub tooltip_bg: RgbaColor,
    pub tooltip_border: RgbaColor,
}

impl ThemeColors {
    pub fn from_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::RetroPlum => Self {
                workspace_bg: COL_WORKSPACE_BG,
                outline: COL_OUTLINE,
                panel_face: COL_PANEL_FACE,
                panel_hi: COL_PANEL_HI,
                panel_sh: COL_PANEL_SH,
                well_bg: COL_WELL_BG,
                well_hi: COL_WELL_HI,
                well_sh: COL_WELL_SH,
                btn_face: COL_BTN_FACE,
                btn_hi: COL_BTN_HI,
                btn_sh: COL_BTN_SH,
                btn_hover_face: COL_BTN_HOVER_FACE,
                btn_hover_hi: COL_BTN_HOVER_HI,
                btn_active_face: COL_BTN_ACTIVE_FACE,
                btn_active_hi: COL_BTN_ACTIVE_HI,
                btn_active_sh: COL_BTN_ACTIVE_SH,
                btn_disabled_face: COL_BTN_DISABLED_FACE,
                btn_disabled_text: COL_BTN_DISABLED_TEXT,
                titlebar_bg: COL_TITLEBAR_BG,
                titlebar_hi: COL_TITLEBAR_HI,
                titlebar_sh: COL_TITLEBAR_SH,
                text: COL_TEXT,
                text_dim: COL_TEXT_DIM,
                text_dark: COL_TEXT_DARK,
                text_shadow: COL_TEXT_SHADOW,
                selection: COL_SELECTION,
                accent: COL_ACCENT_GOLD,
                status_ok: COL_STATUS_OK,
                status_warn: COL_STATUS_WARN,
                status_err: COL_STATUS_ERR,
                tooltip_bg: COL_TOOLTIP_BG,
                tooltip_border: COL_TOOLTIP_BORDER,
            },
            ThemeKind::Midnight => Self {
                workspace_bg: RgbaColor::new(16, 19, 26, 255),
                outline: RgbaColor::new(9, 11, 16, 255),
                panel_face: RgbaColor::new(34, 39, 50, 255),
                panel_hi: RgbaColor::new(56, 64, 82, 255),
                panel_sh: RgbaColor::new(22, 26, 34, 255),
                well_bg: RgbaColor::new(20, 24, 32, 255),
                well_hi: RgbaColor::new(48, 56, 72, 255),
                well_sh: RgbaColor::new(12, 14, 20, 255),
                btn_face: RgbaColor::new(45, 52, 66, 255),
                btn_hi: RgbaColor::new(72, 82, 104, 255),
                btn_sh: RgbaColor::new(26, 31, 40, 255),
                btn_hover_face: RgbaColor::new(58, 67, 86, 255),
                btn_hover_hi: RgbaColor::new(92, 106, 134, 255),
                btn_active_face: RgbaColor::new(44, 146, 184, 255),
                btn_active_hi: RgbaColor::new(98, 210, 246, 255),
                btn_active_sh: RgbaColor::new(24, 90, 118, 255),
                btn_disabled_face: RgbaColor::new(28, 32, 42, 255),
                btn_disabled_text: RgbaColor::new(88, 96, 114, 255),
                titlebar_bg: RgbaColor::new(38, 78, 116, 255),
                titlebar_hi: RgbaColor::new(66, 120, 170, 255),
                titlebar_sh: RgbaColor::new(24, 48, 74, 255),
                text: RgbaColor::new(228, 236, 248, 255),
                text_dim: RgbaColor::new(140, 152, 176, 255),
                text_dark: RgbaColor::new(14, 18, 26, 255),
                text_shadow: RgbaColor::new(10, 13, 19, 255),
                selection: RgbaColor::new(44, 108, 156, 255),
                accent: RgbaColor::new(82, 208, 246, 255),
                status_ok: RgbaColor::new(102, 218, 146, 255),
                status_warn: RgbaColor::new(244, 178, 76, 255),
                status_err: RgbaColor::new(242, 98, 112, 255),
                tooltip_bg: RgbaColor::new(230, 242, 252, 255),
                tooltip_border: RgbaColor::new(24, 34, 48, 255),
            },
            ThemeKind::Slate => Self {
                workspace_bg: RgbaColor::new(28, 30, 34, 255),
                outline: RgbaColor::new(16, 17, 20, 255),
                panel_face: RgbaColor::new(58, 61, 68, 255),
                panel_hi: RgbaColor::new(84, 88, 98, 255),
                panel_sh: RgbaColor::new(38, 40, 46, 255),
                well_bg: RgbaColor::new(36, 38, 44, 255),
                well_hi: RgbaColor::new(72, 76, 86, 255),
                well_sh: RgbaColor::new(22, 24, 28, 255),
                btn_face: RgbaColor::new(72, 76, 84, 255),
                btn_hi: RgbaColor::new(104, 109, 120, 255),
                btn_sh: RgbaColor::new(46, 48, 54, 255),
                btn_hover_face: RgbaColor::new(88, 92, 102, 255),
                btn_hover_hi: RgbaColor::new(124, 130, 142, 255),
                btn_active_face: RgbaColor::new(196, 134, 48, 255),
                btn_active_hi: RgbaColor::new(248, 196, 98, 255),
                btn_active_sh: RgbaColor::new(128, 82, 24, 255),
                btn_disabled_face: RgbaColor::new(48, 50, 56, 255),
                btn_disabled_text: RgbaColor::new(108, 112, 122, 255),
                titlebar_bg: RgbaColor::new(74, 86, 104, 255),
                titlebar_hi: RgbaColor::new(106, 122, 144, 255),
                titlebar_sh: RgbaColor::new(48, 56, 68, 255),
                text: RgbaColor::new(238, 240, 244, 255),
                text_dim: RgbaColor::new(162, 166, 176, 255),
                text_dark: RgbaColor::new(22, 24, 28, 255),
                text_shadow: RgbaColor::new(20, 22, 26, 255),
                selection: RgbaColor::new(82, 106, 138, 255),
                accent: RgbaColor::new(246, 184, 56, 255),
                status_ok: RgbaColor::new(118, 214, 124, 255),
                status_warn: RgbaColor::new(240, 166, 78, 255),
                status_err: RgbaColor::new(236, 98, 108, 255),
                tooltip_bg: RgbaColor::new(248, 238, 202, 255),
                tooltip_border: RgbaColor::new(40, 36, 28, 255),
            },
            ThemeKind::Parchment => Self {
                workspace_bg: RgbaColor::new(196, 186, 168, 255),
                outline: RgbaColor::new(62, 52, 42, 255),
                panel_face: RgbaColor::new(226, 217, 199, 255),
                panel_hi: RgbaColor::new(248, 242, 230, 255),
                panel_sh: RgbaColor::new(178, 167, 148, 255),
                well_bg: RgbaColor::new(202, 192, 174, 255),
                well_hi: RgbaColor::new(238, 230, 214, 255),
                well_sh: RgbaColor::new(152, 141, 122, 255),
                btn_face: RgbaColor::new(212, 202, 184, 255),
                btn_hi: RgbaColor::new(244, 238, 224, 255),
                btn_sh: RgbaColor::new(162, 150, 132, 255),
                btn_hover_face: RgbaColor::new(224, 214, 196, 255),
                btn_hover_hi: RgbaColor::new(252, 248, 238, 255),
                btn_active_face: RgbaColor::new(214, 142, 54, 255),
                btn_active_hi: RgbaColor::new(248, 198, 114, 255),
                btn_active_sh: RgbaColor::new(146, 88, 26, 255),
                btn_disabled_face: RgbaColor::new(206, 198, 184, 255),
                btn_disabled_text: RgbaColor::new(138, 128, 114, 255),
                titlebar_bg: RgbaColor::new(102, 124, 152, 255),
                titlebar_hi: RgbaColor::new(138, 162, 192, 255),
                titlebar_sh: RgbaColor::new(68, 86, 108, 255),
                text: RgbaColor::new(38, 32, 28, 255),
                text_dim: RgbaColor::new(108, 96, 84, 255),
                text_dark: RgbaColor::new(28, 22, 18, 255),
                text_shadow: RgbaColor::new(244, 238, 224, 255),
                selection: RgbaColor::new(112, 144, 184, 255),
                accent: RgbaColor::new(186, 98, 22, 255),
                status_ok: RgbaColor::new(42, 142, 68, 255),
                status_warn: RgbaColor::new(188, 112, 24, 255),
                status_err: RgbaColor::new(188, 48, 58, 255),
                tooltip_bg: RgbaColor::new(252, 246, 218, 255),
                tooltip_border: RgbaColor::new(62, 52, 42, 255),
            },
            ThemeKind::Forest => Self {
                workspace_bg: RgbaColor::new(18, 26, 22, 255),
                outline: RgbaColor::new(10, 15, 12, 255),
                panel_face: RgbaColor::new(38, 52, 44, 255),
                panel_hi: RgbaColor::new(62, 82, 70, 255),
                panel_sh: RgbaColor::new(24, 34, 28, 255),
                well_bg: RgbaColor::new(24, 34, 28, 255),
                well_hi: RgbaColor::new(52, 70, 58, 255),
                well_sh: RgbaColor::new(14, 20, 16, 255),
                btn_face: RgbaColor::new(48, 66, 56, 255),
                btn_hi: RgbaColor::new(76, 100, 86, 255),
                btn_sh: RgbaColor::new(28, 40, 34, 255),
                btn_hover_face: RgbaColor::new(62, 84, 72, 255),
                btn_hover_hi: RgbaColor::new(94, 122, 106, 255),
                btn_active_face: RgbaColor::new(66, 158, 106, 255),
                btn_active_hi: RgbaColor::new(124, 220, 162, 255),
                btn_active_sh: RgbaColor::new(36, 98, 62, 255),
                btn_disabled_face: RgbaColor::new(32, 42, 36, 255),
                btn_disabled_text: RgbaColor::new(94, 114, 102, 255),
                titlebar_bg: RgbaColor::new(48, 92, 70, 255),
                titlebar_hi: RgbaColor::new(76, 134, 104, 255),
                titlebar_sh: RgbaColor::new(30, 58, 44, 255),
                text: RgbaColor::new(228, 240, 232, 255),
                text_dim: RgbaColor::new(144, 168, 152, 255),
                text_dark: RgbaColor::new(14, 22, 18, 255),
                text_shadow: RgbaColor::new(12, 18, 14, 255),
                selection: RgbaColor::new(56, 118, 84, 255),
                accent: RgbaColor::new(136, 228, 156, 255),
                status_ok: RgbaColor::new(118, 224, 142, 255),
                status_warn: RgbaColor::new(240, 178, 78, 255),
                status_err: RgbaColor::new(238, 102, 110, 255),
                tooltip_bg: RgbaColor::new(236, 248, 222, 255),
                tooltip_border: RgbaColor::new(24, 38, 28, 255),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchKind {
    Panel,
    Sunken,
    ButtonNormal,
    ButtonHover,
    ButtonPressed,
    ButtonActive,
    ButtonDisabled,
    TitleBar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Pencil,
    Eraser,
    Eyedropper,
    Bucket,
    Undo,
    Redo,
    Grid,
    EyeOpen,
    EyeClosed,
    Play,
    Pause,
    Plus,
    Trash,
    Export,
    NewCanvas,
    Close,
    Open,
    Home,
    Line,
    Rect,
    Ellipse,
    Select,
    Move,
    Onion,
    Lock,
    Unlock,
    Shade,
    MirrorX,
    MirrorY,
    AlphaLock,
    PixelPerfect,
    ArrowUp,
    ArrowDown,
    Merge,
    Duplicate,
    FilledRect,
    IsoGrid,
    MagicWand,
    Lasso,
    Gradient,
    RadialGradient,
    Text,
}

pub struct Sprite9 {
    pub w: u32,
    pub h: u32,
    pub border: u32,
    pub pixels: Vec<RgbaColor>,
}

impl Sprite9 {
    fn new(w: u32, h: u32, border: u32, fill: RgbaColor) -> Self {
        Self {
            w,
            h,
            border,
            pixels: vec![fill; (w * h) as usize],
        }
    }

    fn set(&mut self, x: u32, y: u32, c: RgbaColor) {
        if x < self.w && y < self.h {
            self.pixels[(y * self.w + x) as usize] = c;
        }
    }

    pub fn get(&self, x: u32, y: u32) -> RgbaColor {
        self.pixels[(y * self.w + x) as usize]
    }
}

fn build_bevel_patch(
    face: RgbaColor,
    hi: RgbaColor,
    sh: RgbaColor,
    outline: RgbaColor,
    sunken: bool,
) -> Sprite9 {
    // 9x9 9-slice patch with a 3px border. Flat look: 1px outline with
    // clipped corners, plus a single soft lip (a light top edge when raised,
    // a dark top edge when sunken) instead of a full four-sided bevel.
    let _ = (hi, sh);
    let mut s = Sprite9::new(9, 9, 3, face);
    for i in 0..9 {
        s.set(i, 0, outline);
        s.set(i, 8, outline);
        s.set(0, i, outline);
        s.set(8, i, outline);
    }
    let lip = if sunken { mix(face, sh, 0.6) } else { mix(face, hi, 0.45) };
    for i in 1..8 {
        s.set(i, 1, lip);
    }
    // Round the corners by one pixel so boxes read softer.
    let clear = RgbaColor::new(0, 0, 0, 0);
    for (x, y) in [(0, 0), (8, 0), (0, 8), (8, 8)] {
        s.set(x, y, clear);
    }
    s
}

/// Linear blend from `a` (t = 0) to `b` (t = 1), opaque.
pub fn mix(a: RgbaColor, b: RgbaColor, t: f32) -> RgbaColor {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    RgbaColor::new(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), 255)
}

pub struct SkinAtlas {
    pub kind: ThemeKind,
    pub colors: ThemeColors,
    pub panel: Sprite9,
    pub sunken: Sprite9,
    pub btn_normal: Sprite9,
    pub btn_hover: Sprite9,
    pub btn_pressed: Sprite9,
    pub btn_active: Sprite9,
    pub btn_disabled: Sprite9,
    pub titlebar: Sprite9,
}

impl Default for SkinAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl SkinAtlas {
    pub fn new() -> Self {
        Self::from_theme(ThemeKind::default())
    }

    pub fn from_theme(kind: ThemeKind) -> Self {
        let c = ThemeColors::from_kind(kind);
        Self {
            kind,
            colors: c,
            panel: build_bevel_patch(c.panel_face, c.panel_hi, c.panel_sh, c.outline, false),
            sunken: build_bevel_patch(c.well_bg, c.well_hi, c.well_sh, c.outline, true),
            btn_normal: build_bevel_patch(c.btn_face, c.btn_hi, c.btn_sh, c.outline, false),
            btn_hover: build_bevel_patch(c.btn_hover_face, c.btn_hover_hi, c.btn_sh, c.outline, false),
            btn_pressed: build_bevel_patch(c.btn_sh, c.btn_hi, c.outline, c.outline, true),
            btn_active: build_bevel_patch(
                c.btn_active_face,
                c.btn_active_hi,
                c.btn_active_sh,
                c.outline,
                false,
            ),
            btn_disabled: build_bevel_patch(
                c.btn_disabled_face,
                c.panel_face,
                c.panel_sh,
                c.outline,
                false,
            ),
            titlebar: build_bevel_patch(
                c.titlebar_bg,
                c.titlebar_hi,
                c.titlebar_sh,
                c.outline,
                false,
            ),
        }
    }

    pub fn set_theme(&mut self, kind: ThemeKind) {
        if self.kind != kind {
            *self = Self::from_theme(kind);
        }
    }

    pub fn patch(&self, kind: PatchKind) -> &Sprite9 {
        match kind {
            PatchKind::Panel => &self.panel,
            PatchKind::Sunken => &self.sunken,
            PatchKind::ButtonNormal => &self.btn_normal,
            PatchKind::ButtonHover => &self.btn_hover,
            PatchKind::ButtonPressed => &self.btn_pressed,
            PatchKind::ButtonActive => &self.btn_active,
            PatchKind::ButtonDisabled => &self.btn_disabled,
            PatchKind::TitleBar => &self.titlebar,
        }
    }
}

// 9x9 crisp pixel-art icons ('.' = transparent, '#' = fg, 'o' = accent)
pub fn icon_bitmap(kind: IconKind) -> &'static [&'static str; 9] {
    match kind {
        IconKind::Pencil => &[
            "......oo.",
            ".....o##o",
            "....###o.",
            "...###...",
            "..###....",
            ".###.....",
            ".##......",
            "##.......",
            ".........",
        ],
        IconKind::Eraser => &[
            ".........",
            "....####.",
            "...#####.",
            "..###ooo.",
            ".###ooo..",
            ".##ooo...",
            ".oooo....",
            "..oo.....",
            ".........",
        ],
        IconKind::Eyedropper => &[
            "......##.",
            ".....####",
            "....##oo.",
            "...#oo...",
            "..#o#....",
            ".#o#.....",
            ".##......",
            "#........",
            ".........",
        ],
        IconKind::Bucket => &[
            "...##....",
            "..#..#...",
            ".######..",
            ".#####oo.",
            "..###.oo.",
            "...#..oo.",
            "......oo.",
            ".......o.",
            ".........",
        ],
        IconKind::Undo => &[
            ".........",
            "...#.....",
            "..##.....",
            ".######..",
            "..##...#.",
            "...#....#",
            "........#",
            ".....###.",
            ".........",
        ],
        IconKind::Redo => &[
            ".........",
            ".....#...",
            ".....##..",
            "..######.",
            ".#...##..",
            "#....#...",
            "#........",
            ".###.....",
            ".........",
        ],
        IconKind::Grid => &[
            ".#..#..#.",
            "#########",
            ".#..#..#.",
            ".#..#..#.",
            "#########",
            ".#..#..#.",
            ".#..#..#.",
            "#########",
            ".#..#..#.",
        ],
        IconKind::EyeOpen => &[
            ".........",
            "..#####..",
            ".#.....#.",
            "#..ooo..#",
            "#..o#o..#",
            "#..ooo..#",
            ".#.....#.",
            "..#####..",
            ".........",
        ],
        IconKind::EyeClosed => &[
            ".........",
            ".........",
            ".........",
            "#.......#",
            ".#######.",
            "..#.#.#..",
            ".........",
            ".........",
            ".........",
        ],
        IconKind::Play => &[
            "..#......",
            "..##.....",
            "..###....",
            "..####...",
            "..#####..",
            "..####...",
            "..###....",
            "..##.....",
            "..#......",
        ],
        IconKind::Pause => &[
            ".........",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".##...##.",
            ".........",
        ],
        IconKind::Plus => &[
            ".........",
            "....#....",
            "....#....",
            "....#....",
            ".#######.",
            "....#....",
            "....#....",
            "....#....",
            ".........",
        ],
        IconKind::Trash => &[
            "...###...",
            ".#######.",
            "..#####..",
            "..#.#.#..",
            "..#.#.#..",
            "..#.#.#..",
            "..#.#.#..",
            "..#####..",
            ".........",
        ],
        IconKind::Export => &[
            "....#....",
            "...###...",
            "..#####..",
            "....#....",
            "....#....",
            ".#.....#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Open => &[
            ".........",
            "###......",
            "#..####..",
            "#......#.",
            "#.oooooo#",
            "#o.....o.",
            "#o....o..",
            "########.",
            ".........",
        ],
        IconKind::Line => &[
            ".........",
            ".......o.",
            "......##.",
            ".....##..",
            "....##...",
            "...##....",
            "..##.....",
            ".o.......",
            ".........",
        ],
        IconKind::Rect => &[
            ".........",
            ".#######.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Ellipse => &[
            ".........",
            "...###...",
            "..#...#..",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            "..#...#..",
            "...###...",
            ".........",
        ],
        IconKind::Select => &[
            ".........",
            ".##.##.#.",
            ".#.......",
            ".......#.",
            ".#.......",
            ".......#.",
            ".#.......",
            ".#.##.##.",
            ".........",
        ],
        IconKind::Move => &[
            "....#....",
            "...###...",
            "....#....",
            ".#..#..#.",
            "#########",
            ".#..#..#.",
            "....#....",
            "...###...",
            "....#....",
        ],
        IconKind::Shade => &[
            ".........",
            "...###...",
            "..#...#..",
            ".#....o#.",
            ".#...oo#.",
            ".#..ooo#.",
            "..#ooo#..",
            "...###...",
            ".........",
        ],
        IconKind::Onion => &[
            ".........",
            ".ooo.....",
            "o...o....",
            "o..###...",
            "o.#o..#..",
            ".o#....#.",
            "..#....#.",
            "...####..",
            ".........",
        ],
        IconKind::Lock => &[
            "...###...",
            "..#...#..",
            "..#...#..",
            ".#######.",
            ".#ooooo#.",
            ".#oo#oo#.",
            ".#ooooo#.",
            ".#######.",
            ".........",
        ],
        IconKind::Unlock => &[
            "...###...",
            "..#...#..",
            "......#..",
            ".#######.",
            ".#.....#.",
            ".#..#..#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Home => &[
            "....#....",
            "...#o#...",
            "..#ooo#..",
            ".#ooooo#.",
            "#########",
            ".#.....#.",
            ".#.##..#.",
            ".#.##..#.",
            ".#######.",
        ],
        IconKind::NewCanvas => &[
            ".#####...",
            ".#...##..",
            ".#....##.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#.....#.",
            ".#######.",
            ".........",
        ],
        IconKind::Close => &[
            ".........",
            ".##...##.",
            "..##.##..",
            "...###...",
            "....#....",
            "...###...",
            "..##.##..",
            ".##...##.",
            ".........",
        ],
        IconKind::MirrorX => &[
            "....o....",
            ".........",
            ".#..o..#.",
            "##.....##",
            "###.o.###",
            "##.....##",
            ".#..o..#.",
            ".........",
            "....o....",
        ],
        IconKind::MirrorY => &[
            "...###...",
            "..#####..",
            "....#....",
            ".........",
            "o.o.o.o.o",
            ".........",
            "....#....",
            "..#####..",
            "...###...",
        ],
        IconKind::AlphaLock => &[
            "...###...",
            "..#...#..",
            "..#...#..",
            ".#######.",
            ".#o.o.o#.",
            ".#.o.o.#.",
            ".#o.o.o#.",
            ".#######.",
            ".........",
        ],
        IconKind::PixelPerfect => &[
            ".........",
            ".......##",
            ".....##..",
            "....#....",
            "..##.....",
            ".#.......",
            "#........",
            ".........",
            ".........",
        ],
        IconKind::ArrowUp => &[
            ".........",
            "....#....",
            "...###...",
            "..#.#.#..",
            ".#..#..#.",
            "....#....",
            "....#....",
            "....#....",
            ".........",
        ],
        IconKind::ArrowDown => &[
            ".........",
            "....#....",
            "....#....",
            "....#....",
            ".#..#..#.",
            "..#.#.#..",
            "...###...",
            "....#....",
            ".........",
        ],
        IconKind::Merge => &[
            ".#######.",
            ".........",
            "....o....",
            "..o.o.o..",
            "...ooo...",
            "....o....",
            ".........",
            ".#######.",
            ".#######.",
        ],
        IconKind::Duplicate => &[
            ".........",
            "#####....",
            "#...#....",
            "#..#####.",
            "#..#...#.",
            "####...#.",
            "...#...#.",
            "...#####.",
            ".........",
        ],
        IconKind::IsoGrid => &[
            "...###...",
            ".##ooo##.",
            "#ooooooo#",
            "#.##o##.#",
            "#...#...#",
            "#...#...#",
            ".##.#.##.",
            "...###...",
            ".........",
        ],
        IconKind::FilledRect => &[
            ".........",
            ".#######.",
            ".#ooooo#.",
            ".#ooooo#.",
            ".#ooooo#.",
            ".#ooooo#.",
            ".#ooooo#.",
            ".#######.",
            ".........",
        ],
        IconKind::MagicWand => &[
            ".....o...",
            "...o.o.o.",
            "....ooo..",
            "...oo.oo.",
            "...##o...",
            "..##.o...",
            ".##......",
            "##.......",
            "#........",
        ],
        IconKind::Lasso => &[
            ".........",
            "..#.#.#..",
            ".#.....#.",
            "#.......#",
            ".#.....#.",
            "..#.#.#..",
            "...o.....",
            "..o......",
            "..oo.....",
        ],
        // Placeholder: a dithered fill from solid to empty.
        IconKind::Gradient => &[
            ".........",
            "#########",
            "#oooo#.##",
            "#ooo#.#.#",
            "#oo#.#..#",
            "#o#.#...#",
            "##.#....#",
            "#########",
            ".........",
        ],
        IconKind::RadialGradient => &[
            ".........",
            "..#####..",
            ".##.#.##.",
            "##.ooo.##",
            "#.ooooo.#",
            "##.ooo.##",
            ".##.#.##.",
            "..#####..",
            ".........",
        ],
        IconKind::Text => &[
            ".........",
            "..#####..",
            "....#....",
            "....#....",
            "....#....",
            "....#....",
            "....#....",
            "....#....",
            ".........",
        ],
    }
}
