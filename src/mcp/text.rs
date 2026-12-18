//! Editable bitmap text tools for Claude.

use serde_json::{json, Map, Value};

use crate::canvas::{parse_hex_color, SharedStudioState, StudioState, TextFont, TextObject};

use super::handlers::{req_i32, req_str, tool_err, tool_ok, ToolCallResult};
use super::protocol::INVALID_PARAMS;

type ToolResult = Result<(ToolCallResult, bool), (i64, String)>;

pub(super) fn definitions() -> Vec<Value> {
    vec![json!({
        "name": "set_text",
        "description": "Create or edit a live bitmap text object on the active frame. If 'layer' names a missing layer, it is created. Without 'layer', updates the active text layer or creates a new Text layer. Existing pixel artwork is never overwritten. Text remains editable in the GUI and project files.",
        "inputSchema": { "type": "object", "properties": {
            "text": { "type": "string", "maxLength": 512, "description": "Replacement text. Omit to keep the current text." },
            "layer": { "type": "string", "description": "Text layer to update or create; default: active text layer, otherwise a new Text N layer" },
            "x": { "type": "integer", "description": "Text origin in canvas pixels" },
            "y": { "type": "integer", "description": "Text origin in canvas pixels" },
            "color": { "type": "string", "description": "Text color as #RGB, #RGBA, #RRGGBB, #RRGGBBAA, or transparent" },
            "font": { "type": "string", "enum": ["standard", "compact"], "description": "standard is 5x7; compact is 3x5" },
            "scale": { "type": "number", "minimum": 0.1, "maximum": 8.0, "description": "Text size multiplier in 0.1 steps" }
        }, "required": [] }
    })]
}

pub(super) fn dispatch(name: &str, args: &Map<String, Value>, state: &SharedStudioState) -> Option<ToolResult> {
    Some(match name {
        "set_text" => set_text(args, state),
        _ => return None,
    })
}

fn lock(state: &SharedStudioState) -> Result<std::sync::MutexGuard<'_, StudioState>, (i64, String)> {
    state.lock().map_err(|_| (INVALID_PARAMS, "StudioState lock poisoned".to_string()))
}

fn optional_i32(args: &Map<String, Value>, key: &str) -> Result<Option<i32>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => req_i32(args, key).map(Some),
    }
}

fn optional_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => req_str(args, key).map(Some),
    }
}

fn optional_number(args: &Map<String, Value>, key: &str) -> Result<Option<f64>, (i64, String)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().map(Some).ok_or_else(|| {
            (INVALID_PARAMS, format!("Parameter '{}' must be a number", key))
        }),
    }
}

fn next_text_layer_name(g: &StudioState) -> String {
    (1..).map(|n| format!("Text {}", n))
        .find(|name| !g.doc.frames[0].layers.iter().any(|layer| layer.name == *name))
        .unwrap_or_else(|| "Text 1".to_string())
}

fn font_name(font: TextFont) -> &'static str {
    match font {
        TextFont::Standard => "standard",
        TextFont::Compact => "compact",
    }
}

fn set_text(args: &Map<String, Value>, state: &SharedStudioState) -> ToolResult {
    let text = optional_str(args, "text")?.map(str::to_string);
    if text.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Ok((tool_err("Text must contain at least one non-space character".to_string()), false));
    }
    if text.as_deref().is_some_and(|value| value.chars().count() > 512) {
        return Ok((tool_err("Text cannot exceed 512 characters".to_string()), false));
    }

    let requested_layer = optional_str(args, "layer")?.map(str::trim);
    if requested_layer.is_some_and(str::is_empty) {
        return Ok((tool_err("Layer name cannot be empty".to_string()), false));
    }
    let x = optional_i32(args, "x")?;
    let y = optional_i32(args, "y")?;
    let color = match optional_str(args, "color")? {
        Some(value) => match parse_hex_color(value) {
            Ok(color) => Some(color),
            Err(error) => return Ok((tool_err(error), false)),
        },
        None => None,
    };
    let font = match optional_str(args, "font")? {
        None => None,
        Some("standard") => Some(TextFont::Standard),
        Some("compact") => Some(TextFont::Compact),
        Some(value) => return Ok((tool_err(format!("Unknown font '{}' (use 'standard' or 'compact')", value)), false)),
    };
    let scale_tenths = match optional_number(args, "scale")? {
        None => None,
        Some(value) if value.is_finite() && (0.1..=8.0).contains(&value) => {
            Some((value * 10.0).round() as u16)
        }
        Some(_) => return Ok((tool_err("Scale must be between 0.1 and 8.0".to_string()), false)),
    };

    let mut g = lock(state)?;
    let frame = g.doc.active_frame;
    let active_layer = g.doc.active_layer;
    let named_layer_idx = requested_layer.and_then(|name| {
        g.doc.frames[0].layers.iter().position(|layer| layer.name == name)
    });
    let active_is_text = g.doc.frames[frame].layers[active_layer].text.is_some();
    let mut layer_idx = if requested_layer.is_some() {
        named_layer_idx
    } else if active_is_text {
        Some(active_layer)
    } else {
        None
    };

    if layer_idx.is_none() && text.is_none() {
        return Ok((tool_err("Provide 'text' when creating a text layer".to_string()), false));
    }

    let before = g.doc.clone();
    let mut created_layer = false;
    if layer_idx.is_none() {
        let name = requested_layer.map(str::to_string).unwrap_or_else(|| next_text_layer_name(&g));
        if let Err(error) = g.doc.manage_layer("create", &name) {
            return Ok((tool_err(error), false));
        }
        layer_idx = g.doc.frames[0].layers.iter().position(|layer| layer.name == name);
        created_layer = true;
    }
    let layer_idx = layer_idx.expect("text layer index resolved or created");
    let target = &g.doc.frames[frame].layers[layer_idx];
    if target.locked {
        return Ok((tool_err(format!("Layer '{}' is locked", target.name)), false));
    }
    if target.tiles.is_some() {
        return Ok((tool_err("Text cannot be placed on a tilemap layer".to_string()), false));
    }
    let old_text = target.text.clone();
    if old_text.is_none() && target.pixels.iter().any(|pixel| pixel.a > 0) {
        return Ok((tool_err(format!("Layer '{}' contains pixel art; choose a new text layer", target.name)), false));
    }
    let Some(text_value) = text.or_else(|| old_text.as_ref().map(|object| object.text.clone())) else {
        return Ok((tool_err("Provide 'text' when creating a text layer".to_string()), false));
    };
    let name = target.name.clone();
    let old_pixels = target.pixels.clone();
    let mut object = old_text.clone().unwrap_or_else(|| {
        TextObject::new("", 0, 0, g.doc.constrain(g.primary_color))
    });
    object.text = text_value;
    if let Some(x) = x { object.x = x; }
    if let Some(y) = y { object.y = y; }
    if let Some(color) = color { object.color = g.doc.constrain(color); }
    if let Some(font) = font { object.font = font; }
    if let Some(scale) = scale_tenths { object.set_scale_tenths(scale); }

    let pixels = object.rasterize(g.doc.width, g.doc.height);
    let changed = created_layer
        || g.doc.active_layer != layer_idx
        || old_text.as_ref() != Some(&object)
        || old_pixels != pixels;
    g.doc.active_layer = layer_idx;
    let target = &mut g.doc.frames[frame].layers[layer_idx];
    target.text = Some(object.clone());
    target.pixels = pixels;

    if changed {
        g.history.push(before);
        g.revision += 1;
        g.last_mcp_tool = Some("set_text".to_string());
    }
    let (bx, by, bw, bh) = object.bounds();
    let result = json!({
        "layer": name,
        "frame": frame,
        "created_layer": created_layer,
        "changed": changed,
        "text": object.text.clone(),
        "position": [object.x, object.y],
        "bounds": { "x": bx, "y": by, "w": bw, "h": bh },
        "color": object.color.to_hex(),
        "font": font_name(object.font),
        "scale": object.scale_tenths() as f64 / 10.0
    });
    Ok((tool_ok(result.to_string()), changed))
}
