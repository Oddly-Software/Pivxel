use crate::canvas::{
    parse_hex_color, RgbaColor, SharedStudioState, TextFont, ToolController, ToolKind,
};

use super::pixui::{PixUi, Rect};
use super::skin::IconKind;
use super::{CanvasViewportState, ExportModalState, NewCanvasModalState};

fn format_text_scale(scale_tenths: u16) -> String {
    format!("{}.{:01}", scale_tenths / 10, scale_tenths % 10)
}

fn parse_text_scale(value: &str) -> Option<u16> {
    let scale = value.trim().parse::<f32>().ok()?;
    scale.is_finite().then_some((scale.clamp(0.1, 8.0) * 10.0).round() as u16)
}

/// Vertical tool strip down the left edge, grouped: paint, shapes, selection, text.
pub fn show_tool_column(
    ui: &mut PixUi<'_>,
    rect: Rect,
    active_tool: &mut ToolKind,
    hotkeys: &crate::prefs::ToolHotkeys,
) {
    ui.panel(rect);
    let groups: [&[(ToolKind, IconKind, &str, &str)]; 4] = [
        &[
            (ToolKind::Pencil, IconKind::Pencil, "Pencil", ""),
            (ToolKind::Eraser, IconKind::Eraser, "Eraser", ""),
            (ToolKind::Shade, IconKind::Shade, "Shade", "  Darken along the palette, Shift: lighten"),
            (ToolKind::BucketFill, IconKind::Bucket, "Bucket Fill", ""),
            (ToolKind::Eyedropper, IconKind::Eyedropper, "Eyedropper", "  or hold Alt"),
        ],
        &[
            (ToolKind::Line, IconKind::Line, "Line", "  Shift: snap to 45 degrees"),
            (ToolKind::Rect, IconKind::Rect, "Rectangle", "  Shift: square, Ctrl: filled"),
            (ToolKind::Ellipse, IconKind::Ellipse, "Ellipse", "  Shift: circle, Ctrl: filled"),
            (ToolKind::Gradient, IconKind::Gradient, "Gradient", "  Drag primary to secondary over the selection,\nor the same-color area under the start. Shift: snap to 45 degrees"),
        ],
        &[
            (ToolKind::Select, IconKind::Select, "Select", "  Shift: add, Ctrl: subtract, Ctrl+A all, Esc clears"),
            (ToolKind::Move, IconKind::Move, "Move", "  Drag or arrow keys"),
            (ToolKind::MagicWand, IconKind::MagicWand, "Magic Wand", "  Shift: add, Ctrl: subtract"),
            (ToolKind::Lasso, IconKind::Lasso, "Lasso", "  Shift: add, Ctrl: subtract"),
        ],
        &[(ToolKind::Text, IconKind::Text, "Text", "  Click to type; click existing text to edit; drag to move\n  Choose 5x7 or compact 3x5 in the toolbar; Enter adds a line")],
    ];
    let size = rect.w - 6;
    let x = rect.x + 3;
    let mut y = rect.y + 4;
    for (gi, group) in groups.iter().enumerate() {
        if gi > 0 {
            ui.separator_h(x + 1, y + 1, size - 2);
            y += 5;
        }
        for &(kind, icon, name, extra) in group.iter() {
            if y + size > rect.bottom() - 2 {
                return;
            }
            let tip = match hotkeys.get(kind) {
                Some(k) => format!("{} ({}){}", name, k.label(), extra),
                None => format!("{}{}", name, extra),
            };
            if ui.button(Rect::new(x, y, size, size), "", Some(icon), *active_tool == kind, true, Some(&tip)) {
                *active_tool = kind;
            }
            y += size + 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_toolbar(
    ui: &mut PixUi<'_>,
    rect: Rect,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    active_tool: &mut ToolKind,
    text_tool: &mut super::canvas_view::TextToolState,
    viewport: &mut CanvasViewportState,
    ui_scale: &mut u32,
    primary_hex_buf: &mut String,
    last_synced_primary: &mut RgbaColor,
    new_canvas_modal: &mut NewCanvasModalState,
    export_modal: &mut ExportModalState,
) {
    ui.panel(rect);

    let (
        primary_color,
        secondary_color,
        brush_size,
        brush_circle,
        pixel_perfect,
        alpha_lock,
        bucket_contiguous,
        shape_filled,
        can_undo,
        can_redo,
        doc_w,
        doc_h,
        mirror_x,
        mirror_y,
        tile_layer,
        iso,
        text_layer,
    ) = {
        let guard = shared_state.lock().expect("studio state lock");
        (
            guard.primary_color,
            guard.secondary_color,
            guard.brush_size,
            guard.brush_circle,
            guard.pixel_perfect,
            guard.alpha_lock,
            guard.bucket_contiguous,
            guard.shape_filled,
            guard.history.can_undo(),
            guard.history.can_redo(),
            guard.doc.width,
            guard.doc.height,
            guard.mirror_x,
            guard.mirror_y,
            guard.doc.is_tile_layer(),
            guard.iso,
            guard.doc.active_layer_ref().text.is_some(),
        )
    };

    if primary_color != *last_synced_primary {
        *last_synced_primary = primary_color;
        *primary_hex_buf = primary_color.to_hex();
    }

    let y = rect.y + 4;
    let h = rect.h - 8;
    let mut x = rect.x + 5;

    // Primary + Secondary color swatches (click secondary to swap, or press X) + hex input
    let swatch_rect = Rect::new(x, y + 1, h - 4, h - 4);
    ui.draw_color_swatch(swatch_rect, primary_color, true);
    if ui.hovered(swatch_rect) {
        ui.set_tooltip(format!("Primary {} (X to swap)", primary_color.to_hex()));
    }
    x += h - 2;

    let sec_rect = Rect::new(x, y + 3, h - 5, h - 5);
    ui.draw_color_swatch(sec_rect, secondary_color, false);
    if ui.hovered(sec_rect) {
        ui.set_tooltip(format!("Secondary {} (click or X to swap)", secondary_color.to_hex()));
        if ui.input.left_pressed {
            shared_state.lock().expect("studio state lock").swap_colors();
        }
    }
    x += h - 3;

    let hex_rect = Rect::new(x, y, 50, h);
    let hex_resp = ui.text_input("primary_hex", hex_rect, primary_hex_buf, "#RRGGBB", 9);
    if hex_resp.committed {
        if let Ok(parsed) = parse_hex_color(primary_hex_buf) {
            let mut guard = shared_state.lock().expect("studio state lock");
            guard.primary_color = parsed;
            *last_synced_primary = parsed;
            *primary_hex_buf = parsed.to_hex();
        } else {
            *primary_hex_buf = primary_color.to_hex();
        }
    } else if hex_resp.changed {
        if let Ok(parsed) = parse_hex_color(primary_hex_buf) {
            let mut guard = shared_state.lock().expect("studio state lock");
            guard.primary_color = parsed;
            *last_synced_primary = parsed;
        }
    }
    x += 53;

    ui.separator_v(x, y + 1, h - 2);
    x += 4;

    if ui.button(
        Rect::new(x, y, 17, h),
        "",
        Some(IconKind::Undo),
        false,
        can_undo,
        Some("Undo (Ctrl+Z)"),
    ) {
        text_tool.finish(shared_state);
        *ui.focused_input = None;
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.undo();
    }
    x += 18;

    if ui.button(
        Rect::new(x, y, 17, h),
        "",
        Some(IconKind::Redo),
        false,
        can_redo,
        Some("Redo (Ctrl+Y)"),
    ) {
        text_tool.finish(shared_state);
        *ui.focused_input = None;
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.redo();
    }
    x += 19;

    ui.separator_v(x, y + 1, h - 2);
    x += 4;

    if ui.button(
        Rect::new(x, y, 17, h),
        "",
        Some(IconKind::Grid),
        viewport.show_grid,
        true,
        Some("Toggle 1x1 Pixel Grid"),
    ) {
        viewport.show_grid = !viewport.show_grid;
    }
    x += 18;

    if ui.button(
        Rect::new(x, y, 17, h),
        "",
        Some(IconKind::Onion),
        viewport.onion_skin,
        true,
        Some("Onion Skin: show previous (red) and next (blue) frames"),
    ) {
        viewport.onion_skin = !viewport.onion_skin;
    }
    x += 18;

    if ui.button(
        Rect::new(x, y, 17, h),
        "",
        Some(IconKind::IsoGrid),
        iso,
        true,
        Some("Isometric Mode (K): 2:1 diamond grid, Shift snaps lines to iso angles.\nTile size in View menu."),
    ) {
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.iso = !guard.iso;
    }
    x += 18;

    for (icon, on, tip, mx) in [
        (IconKind::MirrorX, mirror_x, "Symmetry: mirror strokes left/right across the canvas center (H)", true),
        (IconKind::MirrorY, mirror_y, "Symmetry: mirror strokes up/down across the canvas center (J)", false),
    ] {
        if ui.button(Rect::new(x, y, 17, h), "", Some(icon), on, !tile_layer, Some(tip)) {
            let mut guard = shared_state.lock().expect("studio state lock");
            if mx {
                guard.mirror_x = !guard.mirror_x;
            } else {
                guard.mirror_y = !guard.mirror_y;
            }
            guard.revision += 1;
        }
        x += 18;
    }

    // Alpha Lock toggle
    if ui.button(
        Rect::new(x, y, 17, h),
        "",
        Some(IconKind::AlphaLock),
        alpha_lock,
        !tile_layer,
        Some("Alpha Lock: only paint over existing non-transparent pixels"),
    ) {
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.alpha_lock = !guard.alpha_lock;
    }
    x += 19;

    ui.separator_v(x, y + 1, h - 2);
    x += 4;
    let ctx_start = x;

    // Contextual tool options
    if matches!(*active_tool, ToolKind::Pencil | ToolKind::Eraser | ToolKind::Shade) {
        if ui.button(Rect::new(x, y, 13, h), "-", None, false, brush_size > 1, Some("Smaller Brush ([)")) {
            shared_state.lock().expect("studio state lock").set_brush_size(brush_size - 1);
        }
        x += 14;
        let sz_label = format!("{}px", brush_size);
        let th = ui.theme();
        ui.buf.draw_text(x + 1, y + (h - 7) / 2, &sz_label, th.text);
        x += 20;
        if ui.button(Rect::new(x, y, 13, h), "+", None, false, brush_size < 8, Some("Larger Brush (])")) {
            shared_state.lock().expect("studio state lock").set_brush_size(brush_size + 1);
        }
        x += 15;
        if brush_size >= 3 {
            if ui.button(
                Rect::new(x, y, 17, h),
                "",
                Some(if brush_circle { IconKind::Ellipse } else { IconKind::Rect }),
                false,
                true,
                Some(if brush_circle { "Brush: circle (click for square)" } else { "Brush: square (click for circle)" }),
            ) {
                let mut guard = shared_state.lock().expect("studio state lock");
                guard.brush_circle = !guard.brush_circle;
            }
            x += 19;
        } else if *active_tool == ToolKind::Pencil && brush_size == 1 {
            if ui.button(
                Rect::new(x, y, 17, h),
                "",
                Some(IconKind::PixelPerfect),
                pixel_perfect,
                !tile_layer,
                Some("Pixel-Perfect: auto-clean L-shaped corners"),
            ) {
                let mut guard = shared_state.lock().expect("studio state lock");
                guard.pixel_perfect = !guard.pixel_perfect;
            }
            x += 19;
        }
    } else if *active_tool == ToolKind::BucketFill {
        if ui.button(
            Rect::new(x, y, 26, h),
            "All",
            None,
            !bucket_contiguous,
            !tile_layer,
            Some("Global Fill: replace all matching pixels on layer"),
        ) {
            let mut guard = shared_state.lock().expect("studio state lock");
            guard.bucket_contiguous = !guard.bucket_contiguous;
        }
        x += 28;
    } else if matches!(*active_tool, ToolKind::Rect | ToolKind::Ellipse) {
        if ui.button(Rect::new(x, y, 17, h), "", Some(IconKind::FilledRect), shape_filled, true, Some("Filled shape (or hold Ctrl)")) {
            let mut guard = shared_state.lock().expect("studio state lock");
            guard.shape_filled = !guard.shape_filled;
        }
        x += 19;
    } else if *active_tool == ToolKind::MagicWand {
        let contiguous = shared_state.lock().expect("studio state lock").wand_contiguous;
        if ui.button(
            Rect::new(x, y, 26, h),
            "All",
            None,
            !contiguous,
            !tile_layer,
            Some("Select by Color: pick every pixel of that color on the layer, not just connected ones"),
        ) {
            let mut guard = shared_state.lock().expect("studio state lock");
            guard.wand_contiguous = !guard.wand_contiguous;
        }
        x += 28;
    } else if *active_tool == ToolKind::Gradient {
        let (mode, shape) = {
            let g = shared_state.lock().expect("studio state lock");
            (g.gradient_mode, g.gradient_shape)
        };
        use crate::canvas::gradient::{GradientMode, GradientShape};
        for (m, tip) in [
            (GradientMode::Dither, "Dither: ordered 4x4 Bayer pattern of the two colors (no new colors)"),
            (GradientMode::PaletteSteps, "Palette steps: bands of the palette colors between the two\n(evenly blended bands if they aren't both in the palette)"),
            (GradientMode::Smooth, "Smooth: true RGBA blend (adds in-between colors)"),
        ] {
            let bw = ui.measure(m.label()) + 8;
            if ui.button(Rect::new(x, y, bw, h), m.label(), None, mode == m, !tile_layer, Some(tip)) {
                shared_state.lock().expect("studio state lock").gradient_mode = m;
            }
            x += bw + 1;
        }
        x += 2;
        for (s, icon, tip) in [
            (GradientShape::Linear, IconKind::Gradient, "Linear gradient along the dragged line"),
            (GradientShape::Radial, IconKind::RadialGradient, "Radial gradient: rings around the start point"),
        ] {
            if ui.button(Rect::new(x, y, 17, h), "", Some(icon), shape == s, !tile_layer, Some(tip)) {
                shared_state.lock().expect("studio state lock").gradient_shape = s;
            }
            x += 18;
        }
        x += 1;
    } else if *active_tool == ToolKind::Text {
        let scale_tenths = shared_state.lock().expect("studio state lock").doc.active_layer_ref().text.as_ref()
            .map_or(text_tool.default_scale_tenths, crate::canvas::TextObject::scale_tenths);
        let font = shared_state.lock().expect("studio state lock").doc.active_layer_ref().text.as_ref()
            .map_or(text_tool.default_font, |text| text.font);
        let scale_input_focused = *ui.focused_input == Some("text_scale");
        if !scale_input_focused && !text_tool.scale_input_dirty {
            text_tool.scale_input = format_text_scale(scale_tenths);
        }
        let scale_rect = Rect::new(x, y, 34, h);
        let scale_response = ui.text_input("text_scale", scale_rect, &mut text_tool.scale_input, "1.0", 4);
        text_tool.scale_input_dirty |= scale_response.changed;
        if ui.hovered(scale_rect) {
            ui.set_tooltip("Bitmap text size from 0.1x to 8.0x; use 3x5 for smaller readable text");
        }
        if scale_response.committed || (text_tool.scale_input_dirty && !scale_response.focused) {
            if let Some(value) = parse_text_scale(&text_tool.scale_input) {
                text_tool.set_scale_tenths(shared_state, value);
            } else {
                text_tool.scale_input = format_text_scale(scale_tenths);
            }
            text_tool.scale_input_dirty = false;
        }
        if ui.button(Rect::new(x + 36, y, 14, h), "-", None, false, scale_tenths > 1, Some("Smaller bitmap text (0.1 steps)")) {
            text_tool.adjust_scale(shared_state, -1);
        }
        if ui.button(Rect::new(x + 51, y, 14, h), "+", None, false, scale_tenths < 80, Some("Larger bitmap text (0.1 steps)")) {
            text_tool.adjust_scale(shared_state, 1);
        }
        let compact = font == TextFont::Compact;
        let font_label = if compact { "3x5" } else { "5x7" };
        if ui.button(
            Rect::new(x + 68, y, 32, h),
            font_label,
            None,
            compact,
            true,
            Some(if compact { "Switch to the standard 5x7 bitmap font" } else { "Switch to the compact 3x5 bitmap font" }),
        ) {
            text_tool.set_font(shared_state, if compact { TextFont::Standard } else { TextFont::Compact });
        }
        x += 101;
        if text_layer && ui.button(Rect::new(x, y, 52, h), "To Pixels", None, false, true, Some("Rasterize this text layer so pixel tools can edit it")) {
            text_tool.finish(shared_state);
            let result = shared_state.lock().expect("studio state lock").apply_rasterize_text_layer();
            if result.is_ok() {
                *active_tool = ToolKind::Pencil;
                *ui.focused_input = None;
            }
        }
        if text_layer { x += 54; }
    }

    if x != ctx_start {
        ui.separator_v(x, y + 1, h - 2);
        x += 4;
    }

    if ui.button(
        Rect::new(x, y, 14, h),
        "-",
        None,
        false,
        true,
        Some("Zoom Out"),
    ) {
        viewport.zoom = (viewport.zoom / 1.25).clamp(1.0, 64.0);
    }
    x += 15;

    if ui.button(
        Rect::new(x, y, 14, h),
        "+",
        None,
        false,
        true,
        Some("Zoom In"),
    ) {
        viewport.zoom = (viewport.zoom * 1.25).clamp(1.0, 64.0);
    }
    x += 15;

    if ui.button(
        Rect::new(x, y, 23, h),
        "Fit",
        None,
        false,
        true,
        Some("Reset View"),
    ) {
        viewport.reset_view();
    }
    x += 25;

    ui.separator_v(x, y + 1, h - 2);
    x += 4;

    let scale_label = format!("UI {}x", *ui_scale);
    if ui.button(
        Rect::new(x, y, 33, h),
        &scale_label,
        None,
        false,
        true,
        Some("Toggle Pixel UI Scale (1x / 2x)"),
    ) {
        *ui_scale = if *ui_scale == 2 { 1 } else { 2 };
        viewport.needs_fit = true;
    }

    // Right-aligned New Canvas & Export PNG buttons
    let export_w = 50;
    let new_w = 38;
    let export_x = rect.right() - export_w - 4;
    let new_x = export_x - new_w - 3;

    if new_x > x + 36 {
        if ui.button(
            Rect::new(new_x, y, new_w, h),
            "New",
            Some(IconKind::NewCanvas),
            false,
            true,
            Some("New / Resize Canvas"),
        ) {
            text_tool.finish(shared_state);
            *ui.focused_input = None;
            new_canvas_modal.width_input = doc_w.to_string();
            new_canvas_modal.height_input = doc_h.to_string();
            new_canvas_modal.error = None;
            new_canvas_modal.open_new();
        }
        if ui.button(
            Rect::new(export_x, y, export_w, h),
            "Export",
            Some(IconKind::Export),
            false,
            true,
            Some("Export PNG / Sprite Sheet"),
        ) {
            text_tool.finish(shared_state);
            *ui.focused_input = None;
            export_modal.status = None;
            export_modal.open = true;
        }
    }
}
