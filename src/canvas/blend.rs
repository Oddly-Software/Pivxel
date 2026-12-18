//! Layer blend modes: the separable modes of the W3C Compositing and Blending
//! spec, plus Addition and Subtract (as in Aseprite).
//!
//! A layer's color is first mixed with what is under it,
//! `Cs' = (1 - ab) * Cs + ab * B(Cb, Cs)`, then composited source-over.

use serde::{Deserialize, Serialize};

use super::layer::blend_over;
use super::palette::RgbaColor;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Addition,
    Subtract,
}

impl BlendMode {
    pub const ALL: [BlendMode; 14] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Addition,
        BlendMode::Subtract,
    ];

    pub fn is_normal(&self) -> bool {
        *self == BlendMode::Normal
    }

    /// Display name, e.g. "Color Dodge".
    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::HardLight => "Hard Light",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Addition => "Addition",
            BlendMode::Subtract => "Subtract",
        }
    }

    /// Short tag for narrow UI, e.g. "Mul".
    pub fn short(self) -> &'static str {
        match self {
            BlendMode::Normal => "Nrm",
            BlendMode::Multiply => "Mul",
            BlendMode::Screen => "Scr",
            BlendMode::Overlay => "Ovr",
            BlendMode::Darken => "Drk",
            BlendMode::Lighten => "Lgt",
            BlendMode::ColorDodge => "Ddg",
            BlendMode::ColorBurn => "Brn",
            BlendMode::HardLight => "HdL",
            BlendMode::SoftLight => "SfL",
            BlendMode::Difference => "Dif",
            BlendMode::Exclusion => "Exc",
            BlendMode::Addition => "Add",
            BlendMode::Subtract => "Sub",
        }
    }

    /// snake_case id used in project files and MCP, e.g. "color_dodge".
    pub fn id(self) -> &'static str {
        match self {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
            BlendMode::Darken => "darken",
            BlendMode::Lighten => "lighten",
            BlendMode::ColorDodge => "color_dodge",
            BlendMode::ColorBurn => "color_burn",
            BlendMode::HardLight => "hard_light",
            BlendMode::SoftLight => "soft_light",
            BlendMode::Difference => "difference",
            BlendMode::Exclusion => "exclusion",
            BlendMode::Addition => "addition",
            BlendMode::Subtract => "subtract",
        }
    }

    /// Accepts ids ("color_dodge"), labels ("Color Dodge") and "add"/"sub".
    pub fn parse(s: &str) -> Option<Self> {
        let key: String = s
            .trim()
            .chars()
            .filter(|c| !matches!(c, ' ' | '_' | '-'))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match key.as_str() {
            "add" => return Some(BlendMode::Addition),
            "sub" | "subtraction" => return Some(BlendMode::Subtract),
            _ => {}
        }
        Self::ALL.into_iter().find(|m| m.id().replace('_', "") == key)
    }

    /// Aseprite layer blend mode id; None for modes Pivxel lacks
    /// (Hue, Saturation, Color, Luminosity, Divide).
    pub fn from_aseprite(id: u16) -> Option<Self> {
        Some(match id {
            0 => BlendMode::Normal,
            1 => BlendMode::Multiply,
            2 => BlendMode::Screen,
            3 => BlendMode::Overlay,
            4 => BlendMode::Darken,
            5 => BlendMode::Lighten,
            6 => BlendMode::ColorDodge,
            7 => BlendMode::ColorBurn,
            8 => BlendMode::HardLight,
            9 => BlendMode::SoftLight,
            10 => BlendMode::Difference,
            11 => BlendMode::Exclusion,
            16 => BlendMode::Addition,
            17 => BlendMode::Subtract,
            _ => return None,
        })
    }

    /// Next mode in the list (wraps), or the previous one when `back`.
    pub fn cycle(self, back: bool) -> Self {
        let n = Self::ALL.len();
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[if back { (i + n - 1) % n } else { (i + 1) % n }]
    }
}

impl super::StudioState {
    /// Set a layer's opacity on every frame as one undo step. No-op if unchanged.
    pub fn apply_set_layer_opacity(&mut self, idx: usize, opacity: u8) -> Result<(), String> {
        let unchanged = self.doc.frames.iter().all(|frame| {
            frame.layers.get(idx).is_some_and(|layer| layer.opacity == opacity)
        });
        if unchanged {
            return Ok(());
        }
        let snapshot = self.doc.clone();
        self.doc.set_layer_opacity(idx, opacity)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }

    /// Set a layer's blend mode as one undo step. No-op if unchanged.
    pub fn apply_set_layer_blend(&mut self, idx: usize, mode: BlendMode) -> Result<(), String> {
        let current = self.doc.frames[0].layers.get(idx).map(|l| l.blend);
        if current == Some(mode) {
            return Ok(());
        }
        let snapshot = self.doc.clone();
        self.doc.set_layer_blend(idx, mode)?;
        self.history.push(snapshot);
        self.revision += 1;
        Ok(())
    }
}

/// B(cb, cs) for one channel, both in 0..=1.
pub fn blend_channel(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    fn hard_light(cb: f32, cs: f32) -> f32 {
        if cs <= 0.5 {
            cb * 2.0 * cs
        } else {
            let s = 2.0 * cs - 1.0;
            cb + s - cb * s
        }
    }
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => hard_light(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cb <= 0.0 {
                0.0
            } else if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if cb >= 1.0 {
                1.0
            } else if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        BlendMode::HardLight => hard_light(cb, cs),
        BlendMode::SoftLight => {
            if cs <= 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d = if cb <= 0.25 { ((16.0 * cb - 12.0) * cb + 4.0) * cb } else { cb.sqrt() };
                cb + (2.0 * cs - 1.0) * (d - cb)
            }
        }
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
        BlendMode::Addition => (cb + cs).min(1.0),
        BlendMode::Subtract => (cb - cs).max(0.0),
    }
}

/// Composite `src` onto `dst` (straight RGBA) with a blend mode. Normal is
/// plain source-over; the other modes only affect where `dst` has alpha.
pub fn blend_pixel(dst: RgbaColor, src: RgbaColor, mode: BlendMode) -> RgbaColor {
    if mode == BlendMode::Normal || src.a == 0 || dst.a == 0 {
        return blend_over(dst, src);
    }
    let ab = dst.a as f32 / 255.0;
    let mix = |cb: u8, cs: u8| -> u8 {
        let (b, s) = (cb as f32 / 255.0, cs as f32 / 255.0);
        let v = (1.0 - ab) * s + ab * blend_channel(mode, b, s);
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    let mixed = RgbaColor { r: mix(dst.r, src.r), g: mix(dst.g, src.g), b: mix(dst.b, src.b), a: src.a };
    blend_over(dst, mixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(mode: BlendMode, cb: u8, cs: u8) -> u8 {
        blend_pixel(RgbaColor::new(cb, cb, cb, 255), RgbaColor::new(cs, cs, cs, 255), mode).r
    }

    #[test]
    fn separable_formulas_match_known_values() {
        use BlendMode::*;
        assert_eq!(ch(Normal, 10, 200), 200);
        assert_eq!(ch(Multiply, 255, 128), 128);
        assert_eq!(ch(Multiply, 128, 128), 64);
        assert_eq!(ch(Screen, 128, 128), 192);
        assert_eq!(ch(Screen, 0, 77), 77);
        assert_eq!(ch(Darken, 100, 50), 50);
        assert_eq!(ch(Lighten, 100, 50), 100);
        assert_eq!(ch(Difference, 50, 200), 150);
        assert_eq!(ch(Exclusion, 255, 255), 0);
        assert_eq!(ch(Exclusion, 0, 90), 90);
        assert_eq!(ch(Addition, 200, 100), 255);
        assert_eq!(ch(Addition, 100, 50), 150);
        assert_eq!(ch(Subtract, 200, 50), 150);
        assert_eq!(ch(Subtract, 50, 200), 0);
        // Overlay = hard light with layers swapped: dark backdrop stays dark.
        assert_eq!(ch(Overlay, 64, 255), 128);
        assert_eq!(ch(Overlay, 0, 255), 0);
        assert_eq!(ch(HardLight, 255, 64), 128);
        assert_eq!(ch(HardLight, 100, 127), 100);
        assert_eq!(ch(ColorDodge, 128, 128), 255);
        assert_eq!(ch(ColorDodge, 0, 255), 0);
        assert_eq!(ch(ColorDodge, 51, 102), 85);
        assert_eq!(ch(ColorBurn, 255, 0), 255);
        assert_eq!(ch(ColorBurn, 128, 0), 0);
        assert_eq!(ch(ColorBurn, 204, 153), 170);
        // Soft light: neutral at 50% gray, lightens/darkens gently.
        assert_eq!(ch(SoftLight, 100, 128), 100);
        assert!((blend_channel(SoftLight, 0.25, 1.0) - 0.5).abs() < 1e-6);
        assert!((blend_channel(SoftLight, 0.5, 0.0) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn modes_only_mix_where_backdrop_exists() {
        let src = RgbaColor::new(10, 20, 30, 255);
        for m in BlendMode::ALL {
            assert_eq!(blend_pixel(RgbaColor::TRANSPARENT, src, m), src, "{:?}", m);
            let dst = RgbaColor::new(1, 2, 3, 255);
            assert_eq!(blend_pixel(dst, RgbaColor::TRANSPARENT, m), dst, "{:?}", m);
        }
        // Half-transparent multiply layer over white: halfway to the multiplied color.
        let out = blend_pixel(RgbaColor::WHITE, RgbaColor::new(0, 0, 0, 128), BlendMode::Multiply);
        assert_eq!((out.r, out.a), (127, 255));
    }

    #[test]
    fn names_ids_and_aseprite_ids() {
        for m in BlendMode::ALL {
            assert_eq!(BlendMode::parse(m.id()), Some(m));
            assert_eq!(BlendMode::parse(m.label()), Some(m));
            assert_eq!(m.cycle(false).cycle(true), m);
        }
        assert_eq!(BlendMode::parse("Color-Burn"), Some(BlendMode::ColorBurn));
        assert_eq!(BlendMode::parse("hue"), None);
        assert_eq!(BlendMode::from_aseprite(6), Some(BlendMode::ColorDodge));
        assert_eq!(BlendMode::from_aseprite(17), Some(BlendMode::Subtract));
        assert_eq!(BlendMode::from_aseprite(12), None);
        assert_eq!(BlendMode::Subtract.cycle(false), BlendMode::Normal);
    }
}
