//! Canvas & rendering tools: layer blend modes and the editor's tiled mode.

use std::path::PathBuf;

use serde_json::{json, Map, Value};

use crate::canvas::{BlendMode, SharedStudioState, StackOptions, StudioState, TiledMode};
use crate::export::{
    export_stack_turntable_gif_file, export_stack_turntable_sheet_file, stack_turntable_json,
};

use super::handlers::{opt_bool, req_non_negative_u32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    let modes: Vec<&str> = BlendMode::ALL.iter().map(|m| m.id()).collect();
    vec![
        json!({
            "name": "set_layer_opacity",
            "description": "Set a layer's opacity on every frame. opacity is normalized from 0 (invisible) to 1 (fully opaque). One undo step when changed.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Layer name (default: the active layer)" },
                "opacity": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "0 is invisible, 1 is fully opaque" }
            }, "required": ["opacity"] }
        }),
        json!({
            "name": "set_layer_blend",
            "description": "Set how a layer mixes with the layers under it (all frames). Normal covers; multiply darkens (shadows), screen/addition lighten (glows, light), overlay/soft_light/hard_light add contrast or tint, color_dodge/color_burn intensify, darken/lighten keep the darker/lighter color, difference/exclusion invert, subtract removes. Used by the canvas, preview and every export. One undo step.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Layer name (default: the active layer)" },
                "mode": { "type": "string", "enum": modes }
            }, "required": ["mode"] }
        }),
        json!({
            "name": "set_tiled_mode",
            "description": "Turn the editor's tiled mode on or off: the canvas is shown repeated around itself (3x3 for both, 3x1 for x, 1x3 for y) and drawing in the GUI wraps around the edges. View setting only, not saved. To SEE seams yourself, use preview with tiled instead.",
            "inputSchema": { "type": "object", "properties": {
                "mode": { "type": "string", "enum": ["off", "both", "x", "y"] },
                "dim_copies": { "type": "boolean", "description": "Shade the repeated copies so the real canvas stands out (default: unchanged)" }
            }, "required": ["mode"] }
        }),
        json!({
            "name": "export_stack",
            "description": "Export visible layers of a frame as a 2.5D sprite-stack turntable (bottom layer = z=0). Writes either a spinning animated GIF (.gif) or a turntable PNG sprite sheet (.png, with optional .json metadata).",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": "Output file path (.gif for spinning GIF, .png for turntable sprite sheet)" },
                "format": { "type": "string", "enum": ["gif", "sheet"], "description": "Output format (default: inferred from path extension, .gif -> gif, else sheet)" },
                "angles": { "type": "integer", "minimum": 1, "maximum": 360, "default": 16, "description": "Number of evenly spaced angles around 360 degrees" },
                "start_angle": { "type": "number", "default": 0, "description": "Starting rotation angle in degrees" },
                "step": { "type": "integer", "minimum": 1, "maximum": 8, "default": 1, "description": "Vertical thickness per layer in pixels" },
                "depth_shade": { "type": "boolean", "default": true, "description": "Subtly darken lower layers for 2.5D depth" },
                "rotsprite": { "type": "boolean", "default": true, "description": "Use RotSprite (Scale2x) rotation for cleaner diagonal edges" },
                "scale": { "type": "integer", "minimum": 1, "maximum": 8, "default": 4 },
                "columns": { "type": "integer", "minimum": 1, "description": "Sheet columns (sheet format only; default: one row)" },
                "json": { "type": "boolean", "default": false, "description": "Write sibling .json metadata (sheet format only)" },
                "frame_index": { "type": "integer", "minimum": 0, "description": "Frame to stack (default: active frame)" },
                "fps": { "type": "integer", "minimum": 1, "maximum": 60, "description": "Playback FPS (GIF format only; default: project FPS)" }
            }, "required": ["path"] }
        }),
        json!({
            "name": "remap_palette",
            "description": "Snap non-transparent pixels to the closest colors in the active palette, with optional 4x4 ordered Bayer dithering. One undo step.",
            "inputSchema": { "type": "object", "properties": {
                "dither": { "type": "boolean", "default": true, "description": "Apply 4x4 ordered Bayer dithering" },
                "all_layers": { "type": "boolean", "default": true, "description": "Apply to all unlocked pixel layers (false = active layer only)" },
                "all_frames": { "type": "boolean", "default": false, "description": "Apply across all frames (false = active frame only)" }
            }, "required": [] }
        }),
    ]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "set_layer_opacity" => set_layer_opacity(args, state),
        "set_layer_blend" => set_layer_blend(args, state),
        "set_tiled_mode" => set_tiled_mode(args, state),
        "export_stack" => export_stack(args, state),
        "remap_palette" => remap_palette(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

fn set_layer_blend(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let mode_str = req_str(args, "mode")?;
    let Some(mode) = BlendMode::parse(mode_str) else {
        let ids: Vec<&str> = BlendMode::ALL.iter().map(|m| m.id()).collect();
        return Ok((tool_err(format!("Unknown blend mode '{}' (use one of: {})", mode_str, ids.join(", "))), false));
    };
    let mut g = lock(state)?;
    let idx = match args.get("name").and_then(|v| v.as_str()) {
        None => g.doc.active_layer,
        Some(name) => match g.doc.frames[0].layers.iter().position(|l| l.name == name) {
            Some(i) => i,
            None => return Ok((tool_err(format!("Layer '{}' not found", name)), false)),
        },
    };
    if let Err(e) = g.apply_set_layer_blend(idx, mode) {
        return Ok((tool_err(e), false));
    }
    g.last_mcp_tool = Some("set_layer_blend".to_string());
    let out = json!({ "layer": g.doc.frames[0].layers[idx].name, "blend_mode": mode.id() });
    Ok((tool_ok(out.to_string()), true))
}

fn set_layer_opacity(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let opacity = match args.get("opacity").and_then(Value::as_f64) {
        Some(value) if value.is_finite() && (0.0..=1.0).contains(&value) => (value * 255.0).round() as u8,
        Some(_) => return Ok((tool_err("Opacity must be between 0 and 1".to_string()), false)),
        None => return Err((INVALID_PARAMS, "Parameter 'opacity' must be a number".to_string())),
    };
    let mut g = lock(state)?;
    let idx = match args.get("name") {
        None | Some(Value::Null) => g.doc.active_layer,
        Some(_) => {
            let name = req_str(args, "name")?;
            match g.doc.frames[0].layers.iter().position(|layer| layer.name == name) {
                Some(index) => index,
                None => return Ok((tool_err(format!("Layer '{}' not found", name)), false)),
            }
        }
    };
    let Some(layer) = g.doc.frames[0].layers.get(idx) else {
        return Ok((tool_err(format!("Layer index {} out of range", idx)), false));
    };
    let layer_name = layer.name.clone();
    let changed = g.doc.frames.iter().any(|frame| frame.layers[idx].opacity != opacity);
    if changed {
        if let Err(error) = g.apply_set_layer_opacity(idx, opacity) {
            return Ok((tool_err(error), false));
        }
        g.last_mcp_tool = Some("set_layer_opacity".to_string());
    }
    Ok((tool_ok(json!({
        "layer": layer_name,
        "opacity": opacity as f64 / 255.0,
        "opacity_byte": opacity,
        "changed": changed
    }).to_string()), changed))
}

fn set_tiled_mode(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let mode_str = req_str(args, "mode")?;
    let Some(mode) = TiledMode::parse(mode_str) else {
        return Ok((tool_err(format!("Unknown tiled mode '{}' (use off, both, x or y)", mode_str)), false));
    };
    let mut g = lock(state)?;
    let dim = opt_bool(args, "dim_copies", g.tiled_dim)?;
    g.tiled = mode;
    g.tiled_dim = dim;
    g.last_mcp_tool = Some("set_tiled_mode".to_string());
    g.revision += 1;
    Ok((tool_ok(json!({ "tiled": mode.id(), "dim_copies": dim }).to_string()), true))
}

fn export_stack(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let raw_path = req_str(args, "path")?;
    let path = PathBuf::from(raw_path);
    let is_gif = match args.get("format").and_then(|v| v.as_str()) {
        Some("gif") => true,
        Some("sheet") => false,
        Some(other) => {
            return Ok((tool_err(format!("Unknown format '{}' (use 'gif' or 'sheet')", other)), false));
        }
        None => path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gif")),
    };
    let angles = match args.get("angles") {
        None | Some(Value::Null) => 16,
        Some(_) => req_non_negative_u32(args, "angles")?,
    };
    let start_angle = match args.get("start_angle") {
        None | Some(Value::Null) => 0.0f32,
        Some(v) => match v.as_f64() {
            Some(f) => f as f32,
            None => return Ok((tool_err("start_angle must be a number".to_string()), false)),
        },
    };
    let step = match args.get("step") {
        None | Some(Value::Null) => 1,
        Some(_) => req_non_negative_u32(args, "step")?.clamp(1, crate::canvas::stack::MAX_STACK_STEP),
    };
    let depth_shade = opt_bool(args, "depth_shade", true)?;
    let rotsprite = opt_bool(args, "rotsprite", true)?;
    let scale = match args.get("scale") {
        None | Some(Value::Null) => 4,
        Some(_) => req_non_negative_u32(args, "scale")?.clamp(1, 8),
    };
    let columns = match args.get("columns") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_non_negative_u32(args, "columns")?),
    };
    let write_json = opt_bool(args, "json", false)?;

    let g = lock(state)?;
    let frame_idx = match args.get("frame_index") {
        None | Some(Value::Null) => g.doc.active_frame,
        Some(_) => req_non_negative_u32(args, "frame_index")? as usize,
    };
    let fps = match args.get("fps") {
        None | Some(Value::Null) => g.doc.fps,
        Some(_) => req_non_negative_u32(args, "fps")?.clamp(1, 60),
    };
    let opts = StackOptions {
        angle_deg: start_angle,
        step,
        depth_shade,
        rotsprite,
    };

    if is_gif {
        match export_stack_turntable_gif_file(&g.doc, frame_idx, angles, start_angle, opts, scale, fps, &path) {
            Ok(info) => Ok((
                tool_ok(
                    json!({
                        "path": path.display().to_string(),
                        "format": "gif",
                        "width": info.width,
                        "height": info.height,
                        "angles": info.frames,
                        "colors": info.colors,
                        "exact_colors": info.exact_colors,
                    })
                    .to_string(),
                ),
                false,
            )),
            Err(e) => Ok((tool_err(e), false)),
        }
    } else {
        match export_stack_turntable_sheet_file(&g.doc, frame_idx, angles, start_angle, opts, scale, columns, &path) {
            Ok((sw, sh, fw, fh)) => {
                let mut json_path_out: Option<String> = None;
                if write_json {
                    let jp = path.with_extension("json");
                    let image_name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "turntable.png".to_string());
                    let deg_list = crate::canvas::stack::turntable_angles(angles, start_angle);
                    let meta = stack_turntable_json(fw, fh, &deg_list, columns, &image_name, fps);
                    let text = serde_json::to_vec_pretty(&meta).map_err(|e| (INVALID_PARAMS, e.to_string()))?;
                    if let Err(e) = std::fs::write(&jp, text) {
                        return Ok((tool_err(format!("Failed to write JSON: {}", e)), false));
                    }
                    json_path_out = Some(jp.display().to_string());
                }
                Ok((
                    tool_ok(
                        json!({
                            "path": path.display().to_string(),
                            "format": "sheet",
                            "sheet_size": [sw, sh],
                            "frame_size": [fw, fh],
                            "angles": angles,
                            "json_path": json_path_out,
                        })
                        .to_string(),
                    ),
                    false,
                ))
            }
            Err(e) => Ok((tool_err(e), false)),
        }
    }
}

fn remap_palette(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let dither = opt_bool(args, "dither", true)?;
    let all_layers = opt_bool(args, "all_layers", true)?;
    let all_frames = opt_bool(args, "all_frames", false)?;
    let mut g = lock(state)?;
    let snap = g.doc.clone();
    match crate::canvas::draw::remap_to_palette(&mut g.doc, dither, all_layers, all_frames) {
        Ok(changed) => {
            if changed > 0 {
                g.history.push(snap);
                g.revision += 1;
            }
            g.last_mcp_tool = Some("remap_palette".to_string());
            let out = json!({
                "changed": changed,
                "dither": dither,
                "all_layers": all_layers,
                "all_frames": all_frames,
                "palette_colors": g.doc.palette.colors.len(),
            });
            Ok((tool_ok(out.to_string()), changed > 0))
        }
        Err(e) => Ok((tool_err(e), false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RgbaColor;

    #[test]
    fn blend_and_tiled_tools() {
        let state = StudioState::new_shared();
        {
            let mut g = state.lock().unwrap();
            g.apply_create_canvas(1, 1, RgbaColor::rgb(200, 100, 50), false).unwrap();
            g.apply_manage_layer("create", "Top").unwrap();
            g.doc.set_pixel(0, 0, RgbaColor::rgb(128, 128, 128));
        }
        let args = |v: Value| v.as_object().unwrap().clone();
        let (_, changed) = dispatch("set_layer_blend", &args(json!({ "mode": "multiply" })), &state).unwrap().unwrap();
        assert!(changed);
        {
            let g = state.lock().unwrap();
            assert_eq!(g.doc.frames[0].layers[1].blend, BlendMode::Multiply);
            assert_eq!(g.doc.composite_frame(0).unwrap()[0], RgbaColor::rgb(100, 50, 25));
            assert!(g.history.can_undo());
        }
        let (res, _) = dispatch("set_layer_blend", &args(json!({ "name": "Nope", "mode": "screen" })), &state).unwrap().unwrap();
        assert!(res.is_error);
        let (res, _) = dispatch("set_layer_blend", &args(json!({ "mode": "hue" })), &state).unwrap().unwrap();
        assert!(res.is_error);

        dispatch("set_tiled_mode", &args(json!({ "mode": "x", "dim_copies": false })), &state).unwrap().unwrap();
        let g = state.lock().unwrap();
        assert_eq!((g.tiled, g.tiled_dim), (TiledMode::X, false));
    }
}
