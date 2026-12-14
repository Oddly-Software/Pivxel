use std::time::{Duration, Instant};

use crate::canvas::{SharedStudioState, ToolController};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};
use super::skin::IconKind;
use super::tag_modal::{next_tag_name, tag_color, TagModalState};
use super::PlaybackState;

pub fn advance_playback(
    shared_state: &SharedStudioState,
    playback: &mut PlaybackState,
) -> Option<Duration> {
    if !playback.playing {
        return None;
    }

    let now = Instant::now();
    let dt = playback
        .last_tick
        .map(|prev| now.saturating_duration_since(prev).as_secs_f64())
        .unwrap_or(0.0);
    playback.last_tick = Some(now);

    let (frame_ms, frame_count) = {
        let guard = shared_state.lock().expect("studio state lock");
        (guard.doc.frame_duration_ms(guard.doc.active_frame), guard.doc.frames.len())
    };

    if frame_count == 0 {
        return None;
    }

    // Each frame shows for its own duration (1/FPS unless overridden).
    let frame_period = frame_ms.max(1) as f64 / 1000.0;
    playback.accumulator_secs += dt.min(0.5);

    if playback.accumulator_secs >= frame_period {
        playback.accumulator_secs %= frame_period;
        if frame_count > 1 {
            let mut guard = shared_state.lock().expect("studio state lock");
            let len = guard.doc.frames.len();
            if len > 0 {
                guard.doc.active_frame = (guard.doc.active_frame + 1) % len;
            }
        }
    }

    let remaining = (frame_period - playback.accumulator_secs).max(0.005);
    Some(Duration::from_secs_f64(remaining))
}

pub fn show_timeline_panel(
    ui: &mut PixUi<'_>,
    rect: Rect,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    playback: &mut PlaybackState,
    scroll_x: &mut i32,
    tag_ui: &mut TagModalState,
    audio: &mut crate::audio::TimelineAudio,
) {
    ui.panel(rect);

    let (frame_count, active_frame, mut fps, tags, durations) = {
        let guard = shared_state.lock().expect("studio state lock");
        let d = &guard.doc;
        (
            d.frames.len(),
            d.active_frame,
            d.fps.clamp(1, 24),
            d.tags.clone(),
            (0..d.frames.len())
                .map(|i| (d.frame_duration_ms(i), d.frames[i].duration_ms.is_some()))
                .collect::<Vec<_>>(),
        )
    };
    if tag_ui.range_anchor.is_some_and(|a| a >= frame_count) {
        tag_ui.range_anchor = None;
    }
    // Frames picked for a new tag: Shift+click range, else the active frame.
    let (sel_from, sel_to) = match tag_ui.range_anchor {
        Some(a) => (a.min(active_frame), a.max(active_frame)),
        None => (active_frame, active_frame),
    };

    // Controls are a fixed-height row centered in the (taller) timeline.
    let h = 16.min(rect.h - 8);
    let y = rect.y + (rect.h - h) / 2;
    let ty = rect.y + (rect.h - GLYPH_H) / 2;
    let mut x = rect.x + 6;

    let th = ui.theme();
    ui.buf.draw_text(x, ty, "TIMELINE", th.text_dim);
    x += measure_text("TIMELINE") + 6;
    ui.separator_v(x, y + 1, h - 2);
    x += 5;

    let play_icon = if playback.playing {
        IconKind::Pause
    } else {
        IconKind::Play
    };
    if ui.button(
        Rect::new(x, y, 18, h),
        "",
        Some(play_icon),
        playback.playing,
        true,
        Some("Play / Pause (Space)"),
    ) {
        playback.toggle();
    }
    x += 22;

    let fps_label = format!("{}fps", fps);
    ui.buf.draw_text(x, ty, &fps_label, th.text);
    x += 34;

    if ui.slider_u32("timeline_fps", Rect::new(x, y + 1, 56, h - 2), &mut fps, 1, 24) {
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.doc.set_fps(fps);
    }
    x += 60;

    ui.separator_v(x, y + 1, h - 2);
    x += 5;

    if ui.button(
        Rect::new(x, y, 18, h),
        "",
        Some(IconKind::Plus),
        false,
        true,
        Some("Add Frame"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.apply_add_frame();
    }
    x += 20;

    if ui.button(
        Rect::new(x, y, 18, h),
        "",
        Some(IconKind::Duplicate),
        false,
        true,
        Some("Duplicate Active Frame"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.apply_duplicate_frame();
    }
    x += 20;

    if ui.button(
        Rect::new(x, y, 18, h),
        "",
        Some(IconKind::Trash),
        false,
        frame_count > 1,
        Some("Delete Active Frame"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        let _ = guard.apply_delete_frame();
    }
    x += 20;

    if ui.button(
        Rect::new(x, y, 14, h),
        "<",
        None,
        false,
        active_frame > 0,
        Some("Move Frame Left"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        let _ = guard.apply_move_frame(-1);
    }
    x += 15;

    if ui.button(
        Rect::new(x, y, 14, h),
        ">",
        None,
        false,
        active_frame + 1 < frame_count,
        Some("Move Frame Right"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        let _ = guard.apply_move_frame(1);
    }
    x += 17;

    let tag_tip = if sel_from == sel_to {
        format!("Tag frame F{} as an animation (Shift+click another frame to tag a range)", sel_from + 1)
    } else {
        format!("Tag frames F{}-F{} as an animation", sel_from + 1, sel_to + 1)
    };
    if ui.button(Rect::new(x, y, 26, h), "Tag", None, tag_ui.range_anchor.is_some(), true, Some(&tag_tip)) {
        tool_ctrl.abort_stroke();
        tag_ui.open_new(sel_from, sel_to, next_tag_name(&tags));
    }
    x += 28;

    if let Some(track) = &audio.track {
        let lbl = if audio.muted { "Mute" } else { "Aud" };
        let tip = format!(
            "Audio: {} ({:.1}s) — click to {} (Frame > Clear Audio to remove)",
            track.name,
            track.duration_secs,
            if audio.muted { "unmute" } else { "mute" }
        );
        if ui.button(Rect::new(x, y, 28, h), lbl, None, !audio.muted, true, Some(&tip)) {
            audio.toggle_mute();
        }
        x += 30;
    }

    ui.separator_v(x, y + 1, h - 2);
    x += 5;

    // Scrollable frame tabs, with a lane of tag bars above them.
    let strip_w = (rect.right() - x - 5).max(20);
    let strip = Rect::new(x, rect.y + 3, strip_w, rect.h - 6);
    ui.sunken(strip);

    let full_inner = strip.inset(2);
    let lane_h = GLYPH_H + 3;
    let lane = Rect::new(full_inner.x, full_inner.y, full_inner.w, lane_h);
    let inner = Rect::new(full_inner.x, lane.bottom() + 1, full_inner.w, full_inner.h - lane_h - 1);
    let tab_w = 24;
    let gap = 2;
    let content_w = (frame_count as i32) * (tab_w + gap);
    let max_scroll = (content_w - inner.w).max(0);
    if ui.hovered(strip) && ui.input.scroll_y.abs() > 0.0 {
        *scroll_x = (*scroll_x - (ui.input.scroll_y * 16.0) as i32).clamp(0, max_scroll);
    }
    *scroll_x = (*scroll_x).clamp(0, max_scroll);

    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(full_inner.intersect(prev_clip));
    let tab_x = |idx: usize| inner.x + (idx as i32) * (tab_w + gap) - *scroll_x;

    // Tag lane: one colored bar per tag spanning its frames. Click to edit.
    for (ti, tag) in tags.iter().enumerate() {
        let bx = tab_x(tag.from);
        let bar = Rect::new(bx, lane.y, tab_x(tag.to) + tab_w - bx, lane_h);
        if bar.right() < lane.x || bar.x > lane.right() {
            continue;
        }
        let color = tag_color(ti);
        let hov = ui.hovered(bar.intersect(lane));
        let face = if hov { color } else { mix(color, th.well_bg, 3) };
        ui.buf.fill_rect(bar, face);
        ui.buf.fill_rect(Rect::new(bar.x, bar.y, 2, bar.h), color);
        let arrow = match tag.direction {
            crate::canvas::TagDirection::Forward => "",
            crate::canvas::TagDirection::Reverse => " <",
            crate::canvas::TagDirection::PingPong => " <>",
        };
        let text_clip = bar.inset(1).intersect(full_inner).intersect(prev_clip);
        ui.buf.set_clip(text_clip);
        ui.buf.draw_text(bar.x + 4, lane.y + (lane_h - GLYPH_H) / 2, &format!("{}{}", tag.name, arrow), th.text_dark);
        ui.buf.set_clip(full_inner.intersect(prev_clip));
        if hov {
            let dir = match tag.direction {
                crate::canvas::TagDirection::Forward => "forward",
                crate::canvas::TagDirection::Reverse => "reverse",
                crate::canvas::TagDirection::PingPong => "ping-pong",
            };
            ui.set_tooltip(format!("{}: F{}-F{}, {}\nClick to edit", tag.name, tag.from + 1, tag.to + 1, dir));
            if ui.input.left_pressed {
                tool_ctrl.abort_stroke();
                tag_ui.open_edit(tag);
            }
        }
    }

    let mut frame_t0 = 0.0f64;
    for idx in 0..frame_count {
        let (ms, custom) = durations[idx];
        let frame_dur = ms.max(1) as f64 / 1000.0;
        let t0 = frame_t0;
        let t1 = frame_t0 + frame_dur;
        frame_t0 = t1;

        let fr = Rect::new(tab_x(idx), inner.y, tab_w, inner.h);
        if fr.right() < inner.x || fr.x > inner.right() {
            continue;
        }
        let in_range = tag_ui.range_anchor.is_some() && (sel_from..=sel_to).contains(&idx);
        let tip = format!(
            "F{}: {} ms{}\nShift+click: pick a range to tag or reverse",
            idx + 1,
            ms,
            if custom { " (own timing)" } else { "" }
        );
        let label = format!("F{}", idx + 1);
        if ui.button(fr, &label, None, idx == active_frame || in_range, true, Some(&tip)) {
            tool_ctrl.abort_stroke();
            if ui.input.shift {
                if tag_ui.range_anchor.is_none() {
                    tag_ui.range_anchor = Some(active_frame);
                }
            } else {
                tag_ui.range_anchor = None;
            }
            let mut guard = shared_state.lock().expect("studio state lock");
            let _ = guard.apply_select_frame(idx);
        }
        // Pixel audio waveform strip along the bottom edge of each frame cell.
        if let Some(track) = &audio.track {
            let wf_w = (fr.w - 4).max(1);
            let wf_max_h = 5i32;
            let wf_col = if audio.muted {
                crate::canvas::RgbaColor::new(110, 110, 130, 180)
            } else if idx == active_frame {
                crate::canvas::RgbaColor::new(40, 95, 95, 220)
            } else {
                crate::canvas::RgbaColor::new(80, 215, 190, 210)
            };
            for px in 0..wf_w {
                let st0 = t0 + (px as f64 / wf_w as f64) * frame_dur;
                let st1 = t0 + ((px + 1) as f64 / wf_w as f64) * frame_dur;
                let amp = track.peak_in_range(st0, st1);
                let bh = (amp * wf_max_h as f32).round() as i32;
                if bh > 0 {
                    ui.buf.fill_rect(
                        Rect::new(fr.x + 2 + px, fr.bottom() - 1 - bh, 1, bh),
                        wf_col,
                    );
                }
            }
        }
        // Frames with their own timing get a small dot.
        if custom {
            ui.buf.fill_rect(Rect::new(fr.right() - 4, fr.y + 2, 2, 2), th.accent);
        }
    }

    ui.buf.set_clip(prev_clip);
}

/// Mostly `a`, one `n`th of the way toward `b` (so hovering can show the full color).
fn mix(a: crate::canvas::RgbaColor, b: crate::canvas::RgbaColor, n: u16) -> crate::canvas::RgbaColor {
    let k = |x: u8, y: u8| (((n - 1) * x as u16 + y as u16) / n) as u8;
    crate::canvas::RgbaColor::new(k(a.r, b.r), k(a.g, b.g), k(a.b, b.b), 255)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::canvas::StudioState;

    use super::*;

    #[test]
    fn playback_wraps_active_frame_cleanly() {
        let state = StudioState::new_shared();
        {
            let mut guard = state.lock().unwrap();
            guard.apply_add_frame();
            guard.doc.set_fps(10);
            guard.doc.active_frame = 1;
        }
        let mut playback = PlaybackState {
            playing: true,
            last_tick: Some(Instant::now() - Duration::from_millis(120)),
            accumulator_secs: 0.0,
        };
        let next = advance_playback(&state, &mut playback);
        assert!(next.is_some());
        assert_eq!(state.lock().unwrap().doc.active_frame, 0);
    }
}
