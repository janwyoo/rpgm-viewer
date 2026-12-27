use std::time::Duration;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Painter, Pos2, Rect, Sense,
    Shape, Stroke, Ui, pos2, vec2,
};
use rpgm_enc::Decrypter;

use super::{PlaybackPhase, VideoSession, VideoState};

pub(crate) const CANVAS: Color32 = Color32::from_rgb(8, 9, 13);
pub(crate) const FOOTER: Color32 = Color32::from_rgb(17, 18, 23);
pub(crate) const DIVIDER: Color32 = Color32::from_rgb(36, 38, 46);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0x60, 0xCD, 0xFF);
pub(crate) const ACCENT_HOVER: Color32 = Color32::from_rgb(0x86, 0xDB, 0xFF);
pub(crate) const ACCENT_PRESSED: Color32 = Color32::from_rgb(0x48, 0xB6, 0xE8);
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xF4, 0xF6, 0xF9);
pub(crate) const TEXT_DIM: Color32 = Color32::from_rgb(0xA8, 0xAE, 0xBB);
pub(crate) const TRACK: Color32 = Color32::from_rgb(77, 81, 92);
pub(crate) const ICON_INK: Color32 = Color32::from_rgb(6, 24, 35);
pub(crate) const FOOTER_HEIGHT: f32 = 96.0;
pub(crate) const ICON_LIGHT: Color32 = Color32::from_rgb(0xEB, 0xEE, 0xF4);

#[derive(Default)]
struct FooterAction {
    toggle_mute: bool,
    toggle_fullscreen: bool,
    volume: Option<f32>,
    previous: bool,
    next: bool,
}

pub(crate) fn format_time(duration: Duration) -> String {
    let total = duration.as_secs_f64().max(0.0).floor() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// A round, borderless icon button with only a faint hover halo.  This is the
/// WinUI/Windows 11 Media Player pattern used for all secondary controls.
pub(crate) fn media_button(
    ui: &Ui,
    painter: &Painter,
    center: Pos2,
    tooltip: &str,
    enabled: bool,
) -> bool {
    let hit = Rect::from_center_size(center, vec2(40.0, 40.0));
    let id = ui.id().with(("rpgm-video-media-button", tooltip));
    let response = ui.interact(hit, id, Sense::click());
    let hovered = response.hovered() && enabled;
    if hovered {
        let alpha = if response.is_pointer_button_down_on() { 34 } else { 20 };
        painter.circle_filled(center, 19.5, Color32::from_rgba_unmultiplied(255, 255, 255, alpha));
    }
    let clicked = response.clicked() && enabled;
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if enabled {
        let _ = response.on_hover_text(tooltip);
    }
    clicked
}

pub(crate) fn draw_play(painter: &Painter, center: Pos2, color: Color32) {
    // A small optical offset to the right keeps the triangle visually centred
    // inside its circular button.
    let c = center + vec2(1.8, 0.0);
    let points = vec![
        c + vec2(-7.0, -10.0),
        c + vec2(10.0, 0.0),
        c + vec2(-7.0, 10.0),
    ];
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

pub(crate) fn draw_pause(painter: &Painter, center: Pos2, color: Color32) {
    for dx in [-5.7, 5.7] {
        let rect = Rect::from_center_size(center + vec2(dx, 0.0), vec2(3.8, 19.0));
        painter.rect_filled(rect, CornerRadius::same(1), color);
    }
}

/// Previous-track glyph: a rounded stop bar followed by a left-pointing
/// triangle.  `next` draws the horizontal mirror image.
pub(crate) fn draw_previous_next(painter: &Painter, center: Pos2, next: bool, color: Color32) {
    let mirror = if next { -1.0 } else { 1.0 };
    // In the previous glyph the bar is on the left and the triangle points
    // left; mirroring both around the vertical axis gives the next glyph.
    let bar_x = center.x - mirror * 10.4;
    let bar = Rect::from_center_size(pos2(bar_x, center.y), vec2(2.6, 18.0));
    painter.rect_filled(bar, CornerRadius::same(1), color);
    let tip = pos2(center.x - mirror * 8.2, center.y);
    let outer = center.x + mirror * 8.0;
    painter.add(Shape::convex_polygon(
        vec![
            pos2(outer, center.y - 9.0),
            pos2(outer, center.y + 9.0),
            tip,
        ],
        color,
        Stroke::NONE,
    ));
}

pub(crate) fn draw_speaker(painter: &Painter, center: Pos2, audible: bool, volume: f32, color: Color32) {
    let c = center;
    let body = vec![
        c + vec2(-9.0, -2.7),
        c + vec2(-5.1, -2.7),
        c + vec2(0.4, -7.4),
        c + vec2(0.4, 7.4),
        c + vec2(-5.1, 2.7),
        c + vec2(-9.0, 2.7),
    ];
    painter.add(Shape::convex_polygon(body, color, Stroke::NONE));

    if !audible {
        let stroke = Stroke::new(1.9, color);
        painter.line_segment([c + vec2(4.2, -4.0), c + vec2(12.2, 4.0)], stroke);
        painter.line_segment([c + vec2(12.2, -4.0), c + vec2(4.2, 4.0)], stroke);
        return;
    }

    fn wave(painter: &Painter, c: Pos2, radius: f32, color: Color32) {
        let points: Vec<Pos2> = (0..=12)
            .map(|index| {
                let angle = (-43.0 + 86.0 * index as f32 / 12.0).to_radians();
                c + vec2(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(1.7, color)));
    }
    if volume > 0.005 {
        wave(painter, c + vec2(0.8, 0.0), 6.0, color);
        if volume > 0.48 {
            wave(painter, c + vec2(0.8, 0.0), 10.0, color);
        }
    }
}

pub(crate) fn draw_fullscreen(painter: &Painter, center: Pos2, color: Color32) {
    let radius = 7.5;
    let arm = 4.0;
    let stroke = Stroke::new(1.75, color);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let corner = center + vec2(sx * radius, sy * radius);
        painter.line_segment([corner, corner + vec2(-sx * arm, 0.0)], stroke);
        painter.line_segment([corner, corner + vec2(0.0, -sy * arm)], stroke);
    }
}

/// Draw the thin timeline shared by the video and music panes.  `position`
/// is the live/displayed time; `scrubbing` is the drag preview persisted by
/// the caller. Returns a position to seek to on click/drag release.
pub(crate) fn timeline(
    ui: &Ui,
    painter: &Painter,
    left: f32,
    right: f32,
    y: f32,
    position: Duration,
    total: Duration,
    scrubbing: &mut Option<Duration>,
    enabled: bool,
) -> Option<Duration> {
    let elapsed = scrubbing.unwrap_or(position);
    let label_font = FontId::new(12.5, FontFamily::Proportional);
    let elapsed_rect = painter.text(
        pos2(left, y),
        Align2::LEFT_CENTER,
        format_time(elapsed),
        label_font.clone(),
        TEXT_DIM,
    );
    let total_rect = painter.text(
        pos2(right, y),
        Align2::RIGHT_CENTER,
        format_time(total),
        label_font,
        TEXT_DIM,
    );
    let track_left = elapsed_rect.right() + 13.0;
    let track_right = total_rect.left() - 13.0;
    if track_right <= track_left {
        return None;
    }
    let hit = Rect::from_min_max(pos2(track_left, y - 12.0), pos2(track_right, y + 12.0));
    let response = ui.interact(
        hit,
        ui.id().with("rpgm-video-timeline"),
        if enabled { Sense::click_and_drag() } else { Sense::hover() },
    );

    let pointer_time = response.interact_pointer_pos().map(|pointer| {
        let fraction = ((pointer.x - track_left) / (track_right - track_left)).clamp(0.0, 1.0);
        Duration::from_secs_f64(fraction as f64 * total.as_secs_f64())
    });
    let mut commit = None;
    if enabled {
        if response.dragged() {
            if let Some(target) = pointer_time {
                *scrubbing = Some(target.min(total));
            }
        } else if response.drag_stopped() {
            commit = scrubbing.take().or(pointer_time);
        } else if response.clicked() {
            commit = pointer_time;
        }
    }

    let hovered = response.hovered() || response.dragged();
    let shown = scrubbing.unwrap_or(position);
    let fraction = (shown.as_secs_f64() / total.as_secs_f64()).clamp(0.0, 1.0) as f32;
    let thickness = if hovered { 5.0 } else { 4.0 };
    let track = Rect::from_center_size(
        pos2((track_left + track_right) * 0.5, y),
        vec2(track_right - track_left, thickness),
    );
    painter.rect_filled(track, thickness * 0.5, TRACK);
    let fill_width = (track_right - track_left) * fraction;
    if fill_width > 0.0 {
        let fill = Rect::from_min_size(pos2(track_left, y - thickness * 0.5), vec2(fill_width, thickness));
        painter.rect_filled(fill, thickness * 0.5, ACCENT);
    }
    let knob = pos2(track_left + fraction * (track_right - track_left), y);
    if hovered {
        painter.circle_filled(knob, 6.2, ACCENT_HOVER);
        painter.circle_stroke(
            knob,
            6.2,
            Stroke::new(2.0, Color32::from_black_alpha(105)),
        );
        painter.circle_filled(knob, 4.7, ACCENT_HOVER);
    } else {
        painter.circle_filled(knob, 4.6, ACCENT);
    }

    let _ = response.on_hover_cursor(CursorIcon::PointingHand);
    commit
}

/// The compact speaker + slider group at the right end of the transport row.
pub(crate) fn volume_slider(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    value: f32,
    enabled: bool,
) -> Option<f32> {
    let response = ui.interact(
        rect,
        ui.id().with("rpgm-video-volume-slider"),
        if enabled { Sense::click_and_drag() } else { Sense::hover() },
    );
    let fraction = value.clamp(0.0, 1.0);
    let y = rect.center().y;
    let thickness = if response.hovered() || response.dragged() { 4.0 } else { 3.5 };
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), thickness));
    painter.rect_filled(track, thickness * 0.5, TRACK);
    if fraction > 0.0 && enabled {
        let fill = Rect::from_min_size(
            pos2(rect.left(), y - thickness * 0.5),
            vec2(rect.width() * fraction, thickness),
        );
        painter.rect_filled(fill, thickness * 0.5, ACCENT);
    }
    let knob = pos2(rect.left() + rect.width() * fraction, y);
    let knob_radius = if response.hovered() || response.dragged() { 5.5 } else { 4.6 };
    painter.circle_filled(knob, knob_radius, if enabled { ACCENT } else { TRACK });
    if enabled {
        let changed = if response.clicked() || response.dragged() {
            response.interact_pointer_pos().map(|pointer| {
                ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
            })
        } else {
            None
        };
        let _ = response.on_hover_text(format!("音量 {:.0}%", fraction * 100.0));
        changed
    } else {
        None
    }
}

fn paint_error(painter: &Painter, area: Rect, title: &str, detail: &str) {
    let title_font = FontId::new(21.0, FontFamily::Proportional);
    let detail_font = FontId::new(14.0, FontFamily::Proportional);
    let title_galley = painter.layout_no_wrap(title.to_owned(), title_font, TEXT);
    let detail_galley = painter.layout(
        detail.to_owned(),
        detail_font,
        TEXT_DIM,
        (area.width() - 88.0).clamp(220.0, 640.0),
    );
    let gap = 16.0;
    let total_height = title_galley.size().y + gap + detail_galley.size().y;
    let top = area.center().y - total_height * 0.5;
    let title_x = area.center().x - title_galley.size().x * 0.5;
    let title_height = title_galley.size().y;
    painter.galley(pos2(title_x, top), title_galley, TEXT);
    let detail_x = area.center().x - detail_galley.size().x * 0.5;
    painter.galley(
        pos2(detail_x, top + gap + title_height),
        detail_galley,
        TEXT_DIM,
    );
}

impl VideoState {
    fn paint_footer(
        ui: &Ui,
        painter: &Painter,
        rect: Rect,
        fullscreen: bool,
        effective_volume: f32,
        can_navigate: bool,
        session: &mut VideoSession,
        action: &mut FooterAction,
    ) {
        painter.rect_filled(rect, CornerRadius::same(0), FOOTER);
        painter.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, DIVIDER),
        );
        let left = rect.left() + 22.0;
        let right = rect.right() - 22.0;
        let top = rect.top();
        let timeline_y = top + 21.0;
        let controls_y = top + 62.0;

        let position = session.scrubbing.unwrap_or_else(|| session.position());
        if let Some(target) = timeline(
            ui,
            painter,
            left,
            right,
            timeline_y,
            position,
            session.info.duration,
            &mut session.scrubbing,
            session.error.is_none(),
        ) {
            let was_playing = session.phase == PlaybackPhase::Playing;
            session.seek_to(target, was_playing);
        }

        // Transport controls: previous video, the accent play/pause button,
        // next video.  These three controls are centred in the footer.
        let center_x = rect.center().x;
        let skip_gap = 84.0;
        if media_button(
            ui,
            painter,
            pos2(center_x - skip_gap, controls_y),
            "上一个视频（←）",
            can_navigate,
        ) {
            action.previous = true;
        }
        draw_previous_next(
            painter,
            pos2(center_x - skip_gap, controls_y),
            false,
            if can_navigate { ICON_LIGHT } else { TRACK },
        );

        let play_hit = Rect::from_center_size(pos2(center_x, controls_y), vec2(56.0, 56.0));
        let response = ui.interact(
            play_hit,
            ui.id().with("rpgm-video-play-pause"),
            Sense::click(),
        );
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
        painter.circle_filled(pos2(center_x, controls_y), radius, fill);
        let playing = session.phase == PlaybackPhase::Playing;
        if playing {
            draw_pause(painter, pos2(center_x, controls_y), ICON_INK);
        } else {
            draw_play(painter, pos2(center_x, controls_y), ICON_INK);
        }
        let play_tip = if playing {
            "暂停（空格）"
        } else if session.phase == PlaybackPhase::Ended {
            "重新播放（空格）"
        } else {
            "播放（空格）"
        };
        let clicked = response.clicked();
        let _ = response
            .on_hover_text(play_tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        if clicked {
            session.toggle_play();
        }

        if media_button(
            ui,
            painter,
            pos2(center_x + skip_gap, controls_y),
            "下一个视频（→）",
            can_navigate,
        ) {
            action.next = true;
        }
        draw_previous_next(
            painter,
            pos2(center_x + skip_gap, controls_y),
            true,
            if can_navigate { ICON_LIGHT } else { TRACK },
        );

        // Right-hand utilities mirror the Windows 11 player: volume group,
        // then fullscreen at the far edge.  Silent clips omit the volume group
        // rather than showing a dead slider.
        let fullscreen_center = pos2(right - 18.0, controls_y);
        let fullscreen_tip = if fullscreen {
            "退出全屏（Esc）"
        } else {
            "全屏（F11）"
        };
        if media_button(ui, painter, fullscreen_center, fullscreen_tip, true) {
            action.toggle_fullscreen = true;
        }
        draw_fullscreen(
            painter,
            fullscreen_center,
            Color32::from_rgb(0xEB, 0xEE, 0xF4),
        );

        if session.info.has_audio {
            let audio_ready = session.audio.is_some();
            let full_left = fullscreen_center.x - 20.0;
            let slider_right = full_left - 10.0;
            let slider_width = 84.0;
            let slider_rect = Rect::from_min_max(
                pos2(slider_right - slider_width, controls_y - 12.0),
                pos2(slider_right, controls_y + 12.0),
            );
            let speaker_center = pos2(slider_rect.left() - 22.0, controls_y);
            let effective = effective_volume;
            let audible = effective > 0.005;
            let tip = if !audio_ready {
                session
                    .audio_note
                    .as_deref()
                    .unwrap_or("音频输出不可用")
            } else if audible {
                "静音（M）"
            } else {
                "取消静音（M）"
            };
            if media_button(ui, painter, speaker_center, tip, audio_ready) {
                action.toggle_mute = true;
            }
            draw_speaker(
                painter,
                speaker_center,
                audible && audio_ready,
                effective,
                if audio_ready {
                    Color32::from_rgb(0xEB, 0xEE, 0xF4)
                } else {
                    TRACK
                },
            );
            if let Some(value) = volume_slider(
                ui,
                painter,
                slider_rect,
                if audio_ready { effective } else { 0.0 },
                audio_ready,
            ) {
                action.volume = Some(value);
            }
        }
    }

    /// Draw and drive the entire right-hand video pane.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        decrypter: Option<&Decrypter>,
    ) {
        if let Some(session) = &mut self.session {
            session.update(ctx);
        }
        let fullscreen = self.fullscreen;
        let effective_volume = self.effective_volume();
        let can_navigate = self.playlist.len() > 1 && self.session.is_some();
        let frame = egui::Frame::new()
            .fill(CANVAS)
            .inner_margin(egui::Margin::same(0));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            let _ = ui.allocate_rect(area, Sense::hover());
            let painter = ui.painter_at(area);
            painter.rect_filled(area, CornerRadius::same(0), CANVAS);

            let Some(session) = self.session.as_mut() else {
                if let Some((path, error)) = &self.last_error {
                    let detail = if path.as_os_str().is_empty() {
                        error.clone()
                    } else {
                        format!("{}\n{error}", path.display())
                    };
                    paint_error(&painter, area, "无法播放此视频", &detail);
                }
                return;
            };

            let footer_height = FOOTER_HEIGHT.min(area.height() * 0.3).max(76.0);
            let video_rect = Rect::from_min_max(
                area.min,
                pos2(area.right(), (area.bottom() - footer_height).max(area.top())),
            );
            let footer_rect = Rect::from_min_max(
                pos2(area.left(), video_rect.bottom()),
                area.max,
            );

            if session.error.is_some() {
                if let Some(texture) = &session.texture {
                    let texture_size = texture.size_vec2();
                    let scale = (area.width() / texture_size.x)
                        .min(area.height() / texture_size.y)
                        .max(0.01);
                    let display = Rect::from_center_size(area.center(), texture_size * scale);
                    painter.image(texture.id(), display, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    painter.rect_filled(area, CornerRadius::same(0), Color32::from_black_alpha(170));
                }
                let error = session.error.as_deref().unwrap_or("解码失败");
                paint_error(&painter, area, "无法播放此视频", error);
                return;
            }

            if let Some(texture) = &session.texture {
                let texture_size = texture.size_vec2();
                if texture_size.x > 0.0 && texture_size.y > 0.0 {
                    let scale = (video_rect.width() / texture_size.x)
                        .min(video_rect.height() / texture_size.y)
                        .max(0.01);
                    let display = Rect::from_center_size(video_rect.center(), texture_size * scale);
                    painter.image(
                        texture.id(),
                        display,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // A subdued filename label, like the title shown by the
                // Windows 11 player, sits over the upper-left corner.
                if let Some(name) = session.path.file_name().and_then(|name| name.to_str()) {
                    let galley = painter.layout_no_wrap(
                        name.to_owned(),
                        FontId::new(13.5, FontFamily::Proportional),
                        Color32::from_rgb(0xEA, 0xEE, 0xF5),
                    );
                    let padding = vec2(10.0, 5.0);
                    let pill = Rect::from_min_size(
                        pos2(video_rect.left() + 16.0, video_rect.top() + 14.0),
                        galley.size() + padding * 2.0,
                    );
                    painter.rect_filled(
                        pill,
                        CornerRadius::same(8),
                        Color32::from_rgba_unmultiplied(10, 12, 18, 178),
                    );
                    painter.galley(
                        pill.min + padding,
                        galley,
                        Color32::from_rgb(0xEA, 0xEE, 0xF5),
                    );
                }
            } else {
                paint_loading(ui, &painter, video_rect.center());
            }

            let mut action = FooterAction::default();
            Self::paint_footer(
                ui,
                &painter,
                footer_rect,
                fullscreen,
                effective_volume,
                can_navigate,
                session,
                &mut action,
            );
            let finish = action;
            if finish.previous || finish.next {
                let delta = if finish.previous { -1 } else { 1 };
                let _ = self.play_relative(delta, ctx, decrypter);
                return;
            }
            if finish.toggle_mute {
                self.toggle_mute();
            }
            if let Some(volume) = finish.volume {
                self.set_volume(volume);
            }
            if finish.toggle_fullscreen {
                self.toggle_fullscreen(ctx);
            }
        });
    }
}

fn paint_loading(ui: &Ui, painter: &Painter, center: Pos2) {
    let spinner_rect = Rect::from_center_size(center - vec2(0.0, 12.0), vec2(34.0, 34.0));
    egui::Spinner::new()
        .size(30.0)
        .color(ACCENT)
        .paint_at(ui, spinner_rect);
    painter.text(
        center + vec2(0.0, 28.0),
        Align2::CENTER_CENTER,
        "正在准备视频…",
        FontId::new(13.5, FontFamily::Proportional),
        TEXT_DIM,
    );
}

