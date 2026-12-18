use crate::canvas::{SharedStudioState, ToolController};

use super::pixui::{PixUi, Rect};
use super::skin::IconKind;

#[allow(clippy::too_many_arguments)]
pub fn show_layers_panel(
    ui: &mut PixUi<'_>,
    rect: Rect,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    new_layer_name: &mut String,
    layer_error: &mut Option<String>,
    scroll_y: &mut i32,
) {
    ui.panel(rect);

    let (layers, active_layer) = {
        let guard = shared_state.lock().expect("studio state lock");
        let frame = &guard.doc.frames[guard.doc.active_frame];
        let info: Vec<(String, bool, bool, u8, bool, bool)> = frame
            .layers
            .iter()
            .map(|l| (l.name.clone(), l.visible, l.locked, l.opacity, l.tiles.is_some(), l.text.is_some()))
            .collect();
        (info, guard.doc.active_layer)
    };
    let active_blend = {
        let guard = shared_state.lock().expect("studio state lock");
        guard.doc.frames[guard.doc.active_frame].layers.get(active_layer).map(|l| l.blend)
    };

    let th = ui.theme();
    ui.section_header(rect.x + 6, rect.y + 6, rect.w - 12, "LAYERS");

    let row_y = rect.y + 17;
    let add_w = 18;
    let input_rect = Rect::new(rect.x + 5, row_y, rect.w - 12 - add_w, 15);
    let input_resp = ui.text_input("new_layer", input_rect, new_layer_name, "New layer", 24);
    let add_clicked = ui.button(
        Rect::new(input_rect.right() + 2, row_y, add_w, 15),
        "",
        Some(IconKind::Plus),
        false,
        true,
        Some("Add layer"),
    );

    if add_clicked || input_resp.committed {
        let candidate = if new_layer_name.trim().is_empty() {
            format!("Layer {}", layers.len() + 1)
        } else {
            new_layer_name.trim().to_string()
        };
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        match guard.apply_manage_layer("create", &candidate) {
            Ok(_) => {
                new_layer_name.clear();
                *layer_error = None;
            }
            Err(e) => {
                *layer_error = Some(e);
            }
        }
    }

    let mut list_top = row_y + 19;
    if let Some(err) = layer_error.as_deref() {
        let prev_clip = ui.buf.clip_rect();
        ui.buf.set_clip(rect.inset(4));
        ui.buf.draw_text(rect.x + 6, list_top, err, th.status_err);
        ui.buf.set_clip(prev_clip);
        list_top += 11;
    }

    let del_h = 0;
    let action_h = 17;
    let opacity_h = 18;
    let well_h = (rect.bottom() - list_top - del_h - action_h - opacity_h - 10).max(24);
    let well = Rect::new(rect.x + 5, list_top, rect.w - 10, well_h);
    ui.sunken(well);

    let inner = well.inset(3);
    let item_h = 16;
    let content_h = (layers.len() as i32) * (item_h + 2);
    let max_scroll = (content_h - inner.h).max(0);
    if ui.hovered(well) && ui.input.scroll_y.abs() > 0.0 {
        *scroll_y = (*scroll_y - (ui.input.scroll_y * 12.0) as i32).clamp(0, max_scroll);
    }
    *scroll_y = (*scroll_y).clamp(0, max_scroll);

    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(inner.intersect(prev_clip));

    let mut select_name: Option<String> = None;
    let mut toggle_name: Option<String> = None;
    let mut lock_name: Option<String> = None;

    // Render top-most layer at the top of the stack.
    for (row_idx, (idx, (name, visible, locked, _, is_tiles, is_text))) in layers.iter().enumerate().rev().enumerate() {
        let is_active = idx == active_layer;
        let iy = inner.y + (row_idx as i32) * (item_h + 2) - *scroll_y;
        if iy + item_h < inner.y || iy > inner.bottom() {
            continue;
        }

        let eye_rect = Rect::new(inner.x, iy, 16, item_h);
        let eye_icon = if *visible {
            IconKind::EyeOpen
        } else {
            IconKind::EyeClosed
        };
        if ui.button(
            eye_rect,
            "",
            Some(eye_icon),
            *visible,
            true,
            Some("Toggle visibility"),
        ) {
            toggle_name = Some(name.clone());
        }

        let lock_rect = Rect::new(eye_rect.right() + 2, iy, 16, item_h);
        if ui.button(
            lock_rect,
            "",
            Some(if *locked { IconKind::Lock } else { IconKind::Unlock }),
            *locked,
            true,
            Some(if *locked { "Unlock layer" } else { "Lock layer (blocks drawing)" }),
        ) {
            lock_name = Some(name.clone());
        }

        let name_rect = Rect::new(lock_rect.right() + 2, iy, inner.w - 36, item_h);
        if ui.button(name_rect, name, None, is_active, true, None) {
            select_name = Some(name.clone());
        }
        if *is_tiles {
            // Little 2x2 grid badge marks tilemap layers.
            let (bx, by) = (name_rect.right() - 9, iy + (item_h - 7) / 2);
            let col = if is_active { th.text_dark } else { th.text_dim };
            ui.buf.stroke_rect(Rect::new(bx, by, 7, 7), col);
            ui.buf.fill_rect(Rect::new(bx + 3, by, 1, 7), col);
            ui.buf.fill_rect(Rect::new(bx, by + 3, 7, 1), col);
        } else if *is_text {
            let col = if is_active { th.text_dark } else { th.text_dim };
            ui.buf.draw_text(name_rect.right() - 8, iy + (item_h - 7) / 2, "T", col);
        }
    }

    ui.buf.set_clip(prev_clip);

    // Opacity of the active layer
    let op_y = well.bottom() + 4;
    ui.buf.draw_text(rect.x + 6, op_y + 4, "Op", th.text);
    if let Some((_, _, _, opacity, _, _)) = layers.get(active_layer) {
        let mut pct = (*opacity as u32 * 100 + 127) / 255;
        let blend_w = 24;
        let slider_rect = Rect::new(rect.x + 20, op_y, rect.w - 52 - blend_w, 15);
        let pressed = ui.input.left_pressed && ui.hovered(slider_rect);
        if pressed {
            // One undo step per drag.
            let mut guard = shared_state.lock().expect("studio state lock");
            let snap = guard.doc.clone();
            guard.history.push(snap);
        }
        if ui.slider_u32("layer_opacity", slider_rect, &mut pct, 0, 100) {
            tool_ctrl.abort_stroke();
            let mut guard = shared_state.lock().expect("studio state lock");
            let _ = guard.doc.set_layer_opacity(active_layer, ((pct * 255 + 50) / 100) as u8);
            guard.revision += 1;
        }
        ui.buf.draw_text(slider_rect.right() + 3, op_y + 4, &format!("{}%", pct), th.text_dim);

        // Blend mode: click for the next mode, right-click for the previous one.
        if let Some(mode) = active_blend {
            let blend_rect = Rect::new(rect.right() - 5 - blend_w, op_y, blend_w, 15);
            let tip = format!("Blend mode: {} (click: next, right-click: previous)", mode.label());
            let next = if ui.button(blend_rect, mode.short(), None, !mode.is_normal(), true, Some(&tip)) {
                Some(mode.cycle(false))
            } else if ui.input.right_pressed && ui.hovered(blend_rect) {
                Some(mode.cycle(true))
            } else {
                None
            };
            if let Some(next) = next {
                tool_ctrl.abort_stroke();
                let mut guard = shared_state.lock().expect("studio state lock");
                if let Err(e) = guard.apply_set_layer_blend(active_layer, next) {
                    *layer_error = Some(e);
                }
            }
        }
    }

    let active_name = layers.get(active_layer).map(|(n, ..)| n.clone());
    let can_up = active_layer + 1 < layers.len();
    let can_down = active_layer > 0;
    let ay = op_y + opacity_h;
    // One row of five equal icon buttons: up, down, duplicate, merge, delete.
    let bw = ((rect.w - 10 - 4 * 2) / 5).max(12);
    let step = bw + 2;
    let mut ax = rect.x + 5;
    if ui.button(Rect::new(ax, ay, bw, 15), "", Some(IconKind::ArrowUp), false, can_up, Some("Move layer up")) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_move_layer(1) {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }
    ax += step;
    if ui.button(Rect::new(ax, ay, bw, 15), "", Some(IconKind::ArrowDown), false, can_down, Some("Move layer down")) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_move_layer(-1) {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }
    ax += step;
    if ui.button(Rect::new(ax, ay, bw, 15), "", Some(IconKind::Duplicate), false, active_name.is_some(), Some("Duplicate active layer")) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_duplicate_layer() {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }
    ax += step;
    if ui.button(Rect::new(ax, ay, bw, 15), "", Some(IconKind::Merge), false, can_down, Some("Merge active layer down")) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_merge_layer_down() {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }

    let can_delete = layers.len() > 1 && active_name.is_some();
    ax += step;
    let del_rect = Rect::new(ax, ay, (rect.right() - 5 - ax).max(12), 15);
    let _ = (action_h, del_h);
    if ui.button(
        del_rect,
        "",
        Some(IconKind::Trash),
        false,
        can_delete,
        Some("Delete active layer"),
    ) {
        if let Some(name) = active_name {
            tool_ctrl.abort_stroke();
            let mut guard = shared_state.lock().expect("studio state lock");
            match guard.apply_manage_layer("delete", &name) {
                Ok(_) => *layer_error = None,
                Err(e) => *layer_error = Some(e),
            }
        }
    }

    if let Some(name) = select_name {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_manage_layer("select", &name) {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }

    if let Some(name) = lock_name {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_manage_layer("toggle_lock", &name) {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }

    if let Some(name) = toggle_name {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        if let Err(e) = guard.apply_manage_layer("toggle_visibility", &name) {
            *layer_error = Some(e);
        } else {
            *layer_error = None;
        }
    }
}
