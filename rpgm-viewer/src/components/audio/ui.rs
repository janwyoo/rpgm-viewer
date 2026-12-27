//! Music surfaces, sharing the exact WinUI-style primitives of the video pane:
//! a neutral dark canvas, a thin timeline and a compact vector transport bar.

use super::{AudioState, PlayMode};
use crate::components::video::ui::{
    ACCENT, ACCENT_HOVER, ACCENT_PRESSED, CANVAS, DIVIDER, FOOTER, FOOTER_HEIGHT, ICON_INK,
    ICON_LIGHT, TEXT, TEXT_DIM, TRACK, draw_fullscreen, draw_pause, draw_play,
    draw_previous_next, draw_speaker, format_time, media_button, timeline, volume_slider,
};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Painter, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use rpgm_enc::Decrypter;
use std::time::Duration;

/// Circular two-arrow loop glyph.  Repeat-one gets a small "1" in the middle;
/// play-once is drawn dim to show that looping is off.
fn draw_loop_icon(painter: &Painter, center: Pos2, color: Color32, one: bool) {
    let radius = 11.4;
    let start = (-54.0_f32).to_radians();
    let span = 286.0_f32.to_radians();
    let steps = 30usize;
    let points: Vec<Pos2> = (0..=steps)
        .map(|index| {
            let angle = start + span * index as f32 / steps as f32;
            center + vec2(radius * angle.cos(), radius * angle.sin())
        })
        .collect();
    painter.add(Shape::line(points.clone(), Stroke::new(1.8, color)));
    let end = *points.last().expect("loop arc has points");
    let before = points[points.len().saturating_sub(4)];
    let direction = (end - before).normalized();
    let perpendicular = vec2(-direction.y, direction.x);
    let tip = end + direction * 3.1;
    let base = end - direction * 3.2;
    painter.add(Shape::convex_polygon(
        vec![
            tip,
            base + perpendicular * 3.8,
            base - perpendicular * 3.8,
        ],
        color,
        Stroke::NONE,
    ));
    if one {
        painter.text(
            center + vec2(0.0, 0.3),
            Align2::CENTER_CENTER,
            "1",
            FontId::new(10.0, FontFamily::Proportional),
            color,
        );
    }
}

fn draw_music_note(painter: &Painter, center: Pos2, color: Color32) {
    let left_head = center + vec2(-19.0, 20.0);
    let right_head = center + vec2(19.0, 9.0);
    let radius = 10.5;
    painter.circle_filled(left_head, radius, color);
    painter.circle_filled(right_head, radius, color);
    let left_stem_x = left_head.x + 8.8;
    let right_stem_x = right_head.x + 8.8;
    let left_top = pos2(left_stem_x, left_head.y - 43.0);
    let right_top = pos2(right_stem_x, right_head.y - 43.0);
    let stroke = Stroke::new(4.2, color);
    painter.line_segment(
        [pos2(left_stem_x, left_head.y - 2.0), left_top],
        stroke,
    );
    painter.line_segment(
        [pos2(right_stem_x, right_head.y - 2.0), right_top],
        stroke,
    );
    let beam = vec![
        left_top + vec2(0.0, -1.5),
        left_top + vec2(0.0, 7.0),
        right_top + vec2(0.0, 7.0),
        right_top + vec2(0.0, -1.5),
    ];
    painter.add(Shape::convex_polygon(beam, color, Stroke::NONE));
}

fn play_mode_description(mode: PlayMode) -> &'static str {
    match mode {
        PlayMode::RepeatAll => "列表循环",
        PlayMode::RepeatOne => "单曲循环",
        PlayMode::PlayOnce => "单次播放",
    }
}

fn truncated(name: &str, max_chars: usize) -> String {
    let mut chars = name.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

impl AudioState {
    /// Compact dark transport strip shown under a picture while music keeps
    /// playing.  The full music view uses the same colours, vector icons and
    /// round buttons as the video pane.
    pub fn show(&mut self, ui: &mut Ui, decrypter: Option<&Decrypter>) {
        let metadata = self.get_current_metadata();
        let total = metadata.duration;
        let live = self.scrubbing.unwrap_or_else(|| self.get_current_time()).min(total);
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 68.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(0), FOOTER);
        painter.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, DIVIDER),
        );
        let cy = rect.top() + 31.0;

        let has_tracks = !self.playlist().is_empty();
        let position_text = match (self.current_index(), self.playlist().len()) {
            (Some(index), count) if count > 0 => format!("第 {} / {count} 首", index + 1),
            _ => String::new(),
        };
        let status = if self.is_playing() { "正在播放" } else { "已暂停" };
        let subtitle = if position_text.is_empty() {
            format!("{} / {}  ·  {status}", format_time(live), format_time(total))
        } else {
            format!(
                "{position_text}  ·  {} / {}  ·  {status}",
                format_time(live),
                format_time(total)
            )
        };
        painter.text(
            pos2(rect.left() + 18.0, cy - 10.0),
            Align2::LEFT_CENTER,
            truncated(&metadata.filename, 30),
            FontId::new(14.0, FontFamily::Proportional),
            TEXT,
        );
        painter.text(
            pos2(rect.left() + 18.0, cy + 10.0),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::new(11.0, FontFamily::Proportional),
            TEXT_DIM,
        );

        // Thin progress hairline along the bottom edge of the strip.
        let fraction = if total > Duration::ZERO {
            (live.as_secs_f64() / total.as_secs_f64()).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let line_left = rect.left() + 18.0;
        let line_right = rect.right() - 18.0;
        painter.line_segment(
            [pos2(line_left, rect.bottom() - 5.0), pos2(line_right, rect.bottom() - 5.0)],
            Stroke::new(2.0, TRACK),
        );
        if fraction > 0.0 {
            painter.line_segment(
                [
                    pos2(line_left, rect.bottom() - 5.0),
                    pos2(line_left + (line_right - line_left) * fraction, rect.bottom() - 5.0),
                ],
                Stroke::new(2.0, ACCENT),
            );
        }

        // Right-aligned compact transport: previous, play, next, loop, volume.
        let right_edge = rect.right() - 18.0;
        let speaker_center = pos2(right_edge - 16.0, cy);
        let slider_rect = Rect::from_min_max(
            pos2(speaker_center.x - 24.0 - 68.0, cy - 12.0),
            pos2(speaker_center.x - 24.0, cy + 12.0),
        );
        let loop_center = pos2(slider_rect.left() - 26.0, cy);
        let next_center = pos2(loop_center.x - 44.0, cy);
        let play_center = pos2(next_center.x - 46.0, cy);
        let prev_center = pos2(play_center.x - 46.0, cy);

        let index = self.current_index();
        let total_tracks = self.playlist().len();
        let has_previous = total_tracks > 0 && index.is_some_and(|index| index > 0);
        let has_next = total_tracks > 0 && index.is_some_and(|index| index + 1 < total_tracks);
        if media_button(ui, &painter, prev_center, "上一首（←）", has_previous) {
            self.previous(decrypter);
        }
        draw_previous_next(
            &painter,
            prev_center,
            false,
            if has_previous { ICON_LIGHT } else { TRACK },
        );

        let playing = self.is_playing();
        let radius = if ui.rect_contains_pointer(Rect::from_center_size(play_center, vec2(44.0, 44.0))) {
            19.8
        } else {
            18.8
        };
        painter.circle_filled(play_center, radius, ACCENT);
        if playing {
            draw_pause(&painter, play_center, ICON_INK);
        } else {
            draw_play(&painter, play_center, ICON_INK);
        }
        if media_button(
            ui,
            &painter,
            play_center,
            if playing { "暂停（空格）" } else { "播放（空格）" },
            has_tracks,
        ) {
            if playing {
                self.pause_audio();
            } else {
                self.resume_audio();
            }
        }

        if media_button(ui, &painter, next_center, "下一首（→）", has_next) {
            self.next(decrypter);
        }
        draw_previous_next(
            &painter,
            next_center,
            true,
            if has_next { ICON_LIGHT } else { TRACK },
        );

        let mode = self.play_mode();
        let loop_tip = format!(
            "循环播放：{}（点击切换）",
            play_mode_description(mode)
        );
        if media_button(ui, &painter, loop_center, &loop_tip, true) {
            self.set_play_mode(mode.next());
        }
        draw_loop_icon(
            &painter,
            loop_center,
            if mode == PlayMode::PlayOnce { TRACK } else { ACCENT },
            mode == PlayMode::RepeatOne,
        );

        let volume = self.get_volume();
        let audible = volume > 0.005;
        if media_button(
            ui,
            &painter,
            speaker_center,
            if audible { "静音（M）" } else { "取消静音（M）" },
            true,
        ) {
            self.toggle_mute();
        }
        draw_speaker(&painter, speaker_center, audible, volume, ICON_LIGHT);
        if let Some(value) = volume_slider(ui, &painter, slider_rect, volume, true) {
            self.set_volume(value);
        }
        if self.is_playing() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }

    /// Full right-hand music pane.  Dark artwork area on top, the same
    /// timeline + round transport footer as video; the only extra button is
    /// the loop-mode control beside the volume group.
    pub fn show_full(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        decrypter: Option<&Decrypter>,
    ) {
        let metadata = self.get_current_metadata();
        let total = metadata.duration;
        let index = self.current_index();
        let total_tracks = self.playlist().len();
        let playing = self.is_playing();
        let fullscreen = self.is_fullscreen();
        let volume = self.get_volume();
        let live = self.scrubbing.unwrap_or_else(|| self.get_current_time()).min(total);

        let frame = egui::Frame::new()
            .fill(CANVAS)
            .inner_margin(egui::Margin::same(0));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            let _ = ui.allocate_rect(area, Sense::hover());
            let painter = ui.painter_at(area);
            painter.rect_filled(area, CornerRadius::same(0), CANVAS);

            let footer_height = FOOTER_HEIGHT.min(area.height() * 0.3).max(76.0);
            let content = Rect::from_min_max(
                area.min,
                pos2(area.right(), (area.bottom() - footer_height).max(area.top())),
            );
            let footer_rect = Rect::from_min_max(pos2(area.left(), content.bottom()), area.max);

            // Now-playing artwork: a restrained dark rounded disc with a
            // vector note, then wrapped filename and track/status line.
            let title = painter.layout(
                metadata.filename.clone(),
                FontId::new(28.0, FontFamily::Proportional),
                TEXT,
                (content.width() - 72.0).max(180.0),
            );
            let status = if playing { "正在播放" } else { "已暂停" };
            let subtitle = if total_tracks > 0 {
                format!(
                    "第 {} / {} 首  ·  {status}",
                    index.unwrap_or(0) + 1,
                    total_tracks
                )
            } else {
                status.to_string()
            };
            let subtitle_galley = painter.layout_no_wrap(
                subtitle,
                FontId::new(14.0, FontFamily::Proportional),
                TEXT_DIM,
            );
            let art_size = 140.0;
            let gap_art = 26.0;
            let gap_subtitle = 10.0;
            let block_height = art_size
                + gap_art
                + title.size().y
                + gap_subtitle
                + subtitle_galley.size().y;
            let top = (content.center().y - block_height * 0.5)
                .max(content.top() + 20.0);
            let art_center = pos2(content.center().x, top + art_size * 0.5);
            let art_rect = Rect::from_center_size(art_center, vec2(art_size, art_size));
            painter.rect_filled(art_rect, CornerRadius::same(34), Color32::from_rgb(13, 27, 37));
            painter.rect_stroke(
                art_rect,
                CornerRadius::same(34),
                Stroke::new(1.3, Color32::from_rgb(32, 66, 84)),
                StrokeKind::Inside,
            );
            painter.circle_stroke(
                art_center,
                55.0,
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(96, 205, 255, 0x30)),
            );
            draw_music_note(&painter, art_center + vec2(0.0, 4.0), ACCENT);

            let title_top = top + art_size + gap_art;
            let title_width = title.size().x;
            let title_height = title.size().y;
            painter.galley(
                pos2(content.center().x - title_width * 0.5, title_top),
                title,
                TEXT,
            );
            let subtitle_width = subtitle_galley.size().x;
            painter.galley(
                pos2(
                    content.center().x - subtitle_width * 0.5,
                    title_top + title_height + gap_subtitle,
                ),
                subtitle_galley,
                TEXT_DIM,
            );

            // Transport footer — identical geometry/colours to the video pane.
            painter.rect_filled(footer_rect, CornerRadius::same(0), FOOTER);
            painter.line_segment(
                [footer_rect.left_top(), footer_rect.right_top()],
                Stroke::new(1.0, DIVIDER),
            );
            let left = footer_rect.left() + 22.0;
            let right = footer_rect.right() - 22.0;
            let timeline_y = footer_rect.top() + 21.0;
            let controls_y = footer_rect.top() + 62.0;

            let shown = self.scrubbing.unwrap_or(live).min(total);
            if let Some(target) = timeline(
                ui,
                &painter,
                left,
                right,
                timeline_y,
                shown,
                total,
                &mut self.scrubbing,
                true,
            ) {
                self.scrubbing = None;
                self.seek_to_duration(target);
            }

            let center_x = footer_rect.center().x;
            let gap = 84.0;
            let has_previous = total_tracks > 0 && index.is_some_and(|index| index > 0);
            let has_next = total_tracks > 0 && index.is_some_and(|index| index + 1 < total_tracks);
            let previous_center = pos2(center_x - gap, controls_y);
            if media_button(ui, &painter, previous_center, "上一首（←）", has_previous) {
                self.previous(decrypter);
            }
            draw_previous_next(
                &painter,
                previous_center,
                false,
                if has_previous { ICON_LIGHT } else { TRACK },
            );

            let play_center = pos2(center_x, controls_y);
            let play_hit = Rect::from_center_size(play_center, vec2(56.0, 56.0));
            let response = ui.interact(play_hit, ui.id().with("rpgm-music-play-pause"), Sense::click());
            let hovered = response.hovered();
            let pressed = response.is_pointer_button_down_on();
            let radius = if hovered { 23.8 } else { 22.5 };
            let fill = if pressed {
                ACCENT_PRESSED
            } else if hovered {
                ACCENT_HOVER
            } else {
                ACCENT
            };
            painter.circle_filled(play_center, radius, fill);
            if playing {
                draw_pause(&painter, play_center, ICON_INK);
            } else {
                draw_play(&painter, play_center, ICON_INK);
            }
            let clicked = response.clicked();
            let _ = response
                .on_hover_text(if playing { "暂停（空格）" } else { "播放（空格）" })
                .on_hover_cursor(CursorIcon::PointingHand);
            if clicked {
                if playing {
                    self.pause_audio();
                } else {
                    self.resume_audio();
                }
            }

            let next_center = pos2(center_x + gap, controls_y);
            if media_button(ui, &painter, next_center, "下一首（→）", has_next) {
                self.next(decrypter);
            }
            draw_previous_next(
                &painter,
                next_center,
                true,
                if has_next { ICON_LIGHT } else { TRACK },
            );

            // Right utilities: extra loop-mode button, volume group, fullscreen.
            let fullscreen_center = pos2(right - 18.0, controls_y);
            let fullscreen_tip = if fullscreen {
                "退出全屏（Esc）"
            } else {
                "全屏（F11）"
            };
            if media_button(ui, &painter, fullscreen_center, fullscreen_tip, true) {
                self.toggle_fullscreen(ctx);
            }
            draw_fullscreen(&painter, fullscreen_center, ICON_LIGHT);

            let full_left = fullscreen_center.x - 20.0;
            let slider_right = full_left - 10.0;
            let slider_width = 84.0;
            let slider_rect = Rect::from_min_max(
                pos2(slider_right - slider_width, controls_y - 12.0),
                pos2(slider_right, controls_y + 12.0),
            );
            let speaker_center = pos2(slider_rect.left() - 22.0, controls_y);
            let audible = volume > 0.005;
            if media_button(
                ui,
                &painter,
                speaker_center,
                if audible { "静音（M）" } else { "取消静音（M）" },
                true,
            ) {
                self.toggle_mute();
            }
            draw_speaker(&painter, speaker_center, audible, volume, ICON_LIGHT);
            if let Some(value) = volume_slider(ui, &painter, slider_rect, volume, true) {
                self.set_volume(value);
            }

            // Only difference from the video transport: one extra button for
            // loop playback, cycling list-loop → single-loop → play-once.
            let mode = self.play_mode();
            let loop_center = pos2(speaker_center.x - 38.0, controls_y);
            let loop_tip = format!(
                "循环播放：{}（点击切换）",
                play_mode_description(mode)
            );
            if media_button(ui, &painter, loop_center, &loop_tip, true) {
                self.set_play_mode(mode.next());
            }
            draw_loop_icon(
                &painter,
                loop_center,
                if mode == PlayMode::PlayOnce { TRACK } else { ACCENT },
                mode == PlayMode::RepeatOne,
            );
        });

        if self.is_playing() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }
}

