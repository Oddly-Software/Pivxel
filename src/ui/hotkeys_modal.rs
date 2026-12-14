//! Edit -> Tool Hotkeys: click any tool and press a key (or Shift+key) to rebind it.

use crate::canvas::ToolKind;
use crate::prefs::{ToolHotkeys, ToolKey};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect, SimpleKey};
use super::skin::IconKind;
use super::tool_label;

#[derive(Clone, Debug, Default)]
pub struct HotkeysModalState {
    pub open: bool,
    pub draft: ToolHotkeys,
    /// Tool currently listening for the next keypress.
    pub listening: Option<ToolKind>,
    pub hint: Option<String>,
}

impl HotkeysModalState {
    pub fn open_with(&mut self, current: &ToolHotkeys) {
        self.draft = current.clone();
        self.listening = None;
        self.hint = None;
        self.open = true;
    }
}

/// Returns `Some(new_hotkeys)` when the user clicks Save.
pub fn show_hotkeys_modal(
    ui: &mut PixUi<'_>,
    st: &mut HotkeysModalState,
) -> Option<ToolHotkeys> {
    if !st.open {
        return None;
    }

    ui.modal_blocking = false;
    ui.draw_dim_overlay();

    let mw = 312;
    let mh = 204;
    let mx = (ui.buf.width as i32 - mw) / 2;
    let my = ((ui.buf.height as i32 - mh) / 2).max(2);
    let win = Rect::new(mx, my, mw, mh);

    ui.panel(win);
    let title_r = Rect::new(win.x + 2, win.y + 2, win.w - 4, 16);
    ui.titlebar(title_r, "TOOL HOTKEYS");
    if ui.button(
        Rect::new(title_r.right() - 15, title_r.y + 1, 14, 14),
        "",
        Some(IconKind::Close),
        false,
        true,
        Some("Close"),
    ) {
        st.listening = None;
        st.open = false;
        return None;
    }

    // If waiting for a key, capture the next non-Ctrl/Alt key pressed.
    if let Some(target) = st.listening {
        if ui.input.key_pressed(SimpleKey::Escape) {
            st.listening = None;
            st.hint = None;
        } else if ui.input.key_pressed(SimpleKey::Backspace) || ui.input.key_pressed(SimpleKey::Delete) {
            st.draft.set(target, None);
            st.hint = Some(format!("Cleared {} hotkey", tool_label(target)));
            st.listening = None;
        } else if !ui.input.ctrl && !ui.input.alt {
            for &k in &ui.input.keys_pressed {
                if let SimpleKey::Char(c) = k {
                    if c.is_ascii_graphic() {
                        let bind = ToolKey::new(c.to_ascii_lowercase(), ui.input.shift);
                        st.draft.set(target, Some(bind));
                        st.hint = Some(format!("{} -> {}", tool_label(target), bind.label()));
                        st.listening = None;
                        break;
                    }
                }
            }
        }
    }

    let th = ui.theme();
    let left = win.x + 8;
    let top = title_r.bottom() + 6;
    ui.buf.draw_text(
        left,
        top,
        if st.listening.is_some() {
            "Press a key (or Shift+key), Backspace to clear, Esc to cancel"
        } else {
            "Click a hotkey button, then press a new key to reassign it."
        },
        if st.listening.is_some() { th.accent } else { th.text_dim },
    );

    // Two-column layout for all 13 tools (7 left, 6 right).
    let col_w = (win.w - 24) / 2;
    let row_h = 18;
    let btn_w = 52;
    let grid_y = top + GLYPH_H + 8;

    for (i, &tool) in ToolHotkeys::ALL_TOOLS.iter().enumerate() {
        let col = if i < 7 { 0 } else { 1 };
        let row = if i < 7 { i } else { i - 7 };
        let rx = left + col * (col_w + 8);
        let ry = grid_y + (row as i32) * row_h;

        ui.buf.draw_text(rx, ry + (15 - GLYPH_H) / 2, tool_label(tool), th.text);

        let is_listening = st.listening == Some(tool);
        let key_lbl = if is_listening {
            "Key...".to_string()
        } else {
            st.draft.label(tool)
        };
        let tip = if is_listening {
            "Press any key (Shift+key supported) or Backspace to unbind"
        } else {
            "Click to reassign this tool's hotkey"
        };
        if ui.button(
            Rect::new(rx + col_w - btn_w, ry, btn_w, 15),
            &key_lbl,
            None,
            is_listening,
            true,
            Some(tip),
        ) {
            st.listening = if is_listening { None } else { Some(tool) };
        }
    }

    if let Some(msg) = &st.hint {
        ui.buf.draw_text(left, win.bottom() - 36, msg, th.status_ok);
    }

    let btn_y = win.bottom() - 22;
    let reset_w = measure_text("Reset Defaults") + 14;
    if ui.button(
        Rect::new(left, btn_y, reset_w, 16),
        "Reset Defaults",
        None,
        false,
        true,
        Some("Restore all default tool hotkeys"),
    ) {
        st.draft = ToolHotkeys::default();
        st.listening = None;
        st.hint = Some("Restored default hotkeys".to_string());
    }

    let bw = 58;
    let save_clicked = ui.button(
        Rect::new(win.right() - 8 - bw * 2 - 6, btn_y, bw, 16),
        "Save",
        None,
        true,
        true,
        None,
    );
    let cancel_clicked = ui.button(
        Rect::new(win.right() - 8 - bw, btn_y, bw, 16),
        "Cancel",
        None,
        false,
        true,
        None,
    );

    if cancel_clicked {
        st.listening = None;
        st.open = false;
        return None;
    }
    if save_clicked {
        st.listening = None;
        st.open = false;
        return Some(st.draft.clone());
    }
    None
}
