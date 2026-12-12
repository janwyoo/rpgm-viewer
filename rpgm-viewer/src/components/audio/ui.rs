use super::{AudioState, PlayMode};
use egui::RichText;
use rpgm_enc::Decrypter;
use std::time::Duration;

impl AudioState {
    /// Compact transport bar shown at the bottom of the window (only while a
    /// picture is open and music keeps playing).
    pub fn show(&mut self, ui: &mut egui::Ui, decrypter: Option<&Decrypter>) {
        let metadata = self.get_current_metadata();
        let current_time = self.get_current_time();
        let total_duration = metadata.duration;
        let mut volume = self.get_volume();
        let position_text = match (self.current_index(), self.playlist().len()) {
            (Some(index), total) if total > 0 => format!("{}/{}", index + 1, total),
            _ => String::new(),
        };

        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&metadata.filename).size(18.0).strong());
                if !position_text.is_empty() {
                    ui.label(RichText::new(position_text).size(14.0).weak());
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let slider = egui::Slider::new(&mut volume, 0.0..=1.0)
                        .show_value(false)
                        .text("音量");

                    if ui.add_sized([100.0, 20.0], slider).changed() {
                        self.set_volume(volume);
                    }

                    if volume > 0.5 {
                        ui.label("🔊");
                    } else if volume > 0.0 {
                        ui.label("🔉");
                    } else {
                        ui.label("🔈");
                    }

                    ui.add_space(12.0);

                    let mode = self.play_mode();
                    if ui
                        .small_button(RichText::new(mode.short()).size(16.0))
                        .on_hover_text(format!("播放模式：{}（点击切换）", mode.label()))
                        .clicked()
                    {
                        self.set_play_mode(mode.next());
                    }

                    if ui
                        .button(RichText::new("⏹").size(18.0))
                        .on_hover_text("停止")
                        .clicked()
                    {
                        self.stop_audio();
                    }

                    if self.is_playing() {
                        if ui
                            .button(RichText::new("⏸").size(18.0))
                            .on_hover_text("暂停")
                            .clicked()
                        {
                            self.pause_audio();
                        }
                    } else if ui
                        .button(RichText::new("▶").size(18.0))
                        .on_hover_text("播放")
                        .clicked()
                    {
                        self.resume_audio();
                    }

                    let has_next = self
                        .current_index()
                        .is_some_and(|index| index + 1 < self.playlist().len());
                    if ui
                        .add_enabled(
                            has_next,
                            egui::Button::new(RichText::new("⏭").size(18.0)),
                        )
                        .on_hover_text("下一首")
                        .clicked()
                    {
                        self.next(decrypter);
                    }

                    let has_previous = self.current_index().is_some_and(|index| index > 0);
                    if ui
                        .add_enabled(
                            has_previous,
                            egui::Button::new(RichText::new("⏮").size(18.0)),
                        )
                        .on_hover_text("上一首")
                        .clicked()
                    {
                        self.previous(decrypter);
                    }
                });
            });

            ui.add_space(5.0);

            ui.horizontal(|ui| {
                ui.label(format_duration(current_time));

                let mut current_pos = self.get_current_position();

                let timeline_response = ui.add(
                    egui::Slider::new(&mut current_pos, 0.0..=1.0)
                        .show_value(false)
                        .trailing_fill(true),
                );

                if timeline_response.drag_stopped() || timeline_response.clicked() {
                    self.seek_to_percent(current_pos);
                }

                ui.label(format_duration(total_duration));
            });
        });
    }

    /// Big central player: a single rounded card, vertically centred, with the
    /// title, a long progress bar and oversized transport buttons.
    pub fn show_full(&mut self, ui: &mut egui::Ui, decrypter: Option<&Decrypter>) {
        let metadata = self.get_current_metadata();
        let total_duration = metadata.duration;
        let current_time = self.get_current_time();
        let mut seek = self.get_current_position();
        let mut volume = self.get_volume();
        let index = self.current_index();
        let total_tracks = self.playlist().len();

        egui::CentralPanel::default().show(ui, |ui| {
            const CARD_HEIGHT: f32 = 345.0;
            let card_width = (ui.available_width() * 0.58).clamp(420.0, 820.0);
            let top_space = ((ui.available_height() - CARD_HEIGHT) * 0.45).max(24.0);

            ui.add_space(top_space);

            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(24, 24, 31))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgb(46, 42, 62),
                    ))
                    .corner_radius(egui::CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(30, 26))
                    .show(ui, |ui| {
                        ui.set_width(card_width - 60.0);

                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("正在播放").size(12.0).weak());
                            ui.add_space(8.0);
                            ui.label(RichText::new(&metadata.filename).size(30.0).strong());
                            if total_tracks > 0 {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "第 {} / {} 首",
                                        index.unwrap_or(0) + 1,
                                        total_tracks
                                    ))
                                    .size(12.0)
                                    .weak(),
                                );
                            }
                        });

                        ui.add_space(28.0);

                        // Long progress bar, centred with times on both ends.
                        let slider_width = (ui.available_width() - 150.0).max(200.0);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format_duration(current_time))
                                        .monospace()
                                        .size(14.0),
                                );
                                ui.scope(|ui| {
                                    ui.spacing_mut().slider_width = slider_width;
                                    ui.spacing_mut().slider_rail_height = 6.0;
                                    let timeline = ui.add(
                                        egui::Slider::new(&mut seek, 0.0..=1.0)
                                            .show_value(false)
                                            .trailing_fill(true),
                                    );
                                    if timeline.drag_stopped() || timeline.clicked() {
                                        self.seek_to_percent(seek);
                                    }
                                });
                                ui.label(
                                    RichText::new(format_duration(total_duration))
                                        .monospace()
                                        .size(14.0),
                                );
                            });
                        });

                        ui.add_space(24.0);

                        // One row, four identical square buttons; the play button
                        // is only distinguished by its accent colour.
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 14.0;

                                let has_previous = index.is_some_and(|index| index > 0);
                                let has_next = index.is_some_and(|index| index + 1 < total_tracks);
                                let square = egui::vec2(64.0, 64.0);

                                if ui
                                    .add_enabled(
                                        has_previous,
                                        egui::Button::new(RichText::new("⏮").size(26.0))
                                            .min_size(square),
                                    )
                                    .on_hover_text("上一首")
                                    .clicked()
                                {
                                    self.previous(decrypter);
                                }

                                let playing = self.is_playing();
                                let play_label = if playing { "⏸" } else { "▶" };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(play_label).size(26.0))
                                            .min_size(square)
                                            .fill(egui::Color32::from_rgb(96, 74, 168)),
                                    )
                                    .on_hover_text(if playing { "暂停" } else { "播放" })
                                    .clicked()
                                {
                                    if playing {
                                        self.pause_audio();
                                    } else {
                                        self.resume_audio();
                                    }
                                }

                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("⏭").size(26.0))
                                            .min_size(square),
                                    )
                                    .on_hover_text("下一首")
                                    .clicked()
                                {
                                    self.next(decrypter);
                                }

                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("⏹").size(22.0))
                                            .min_size(square),
                                    )
                                    .on_hover_text("停止")
                                    .clicked()
                                {
                                    self.stop_audio();
                                }
                            });
                        });

                        ui.add_space(18.0);

                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("音量").size(12.0).weak());
                                if ui
                                    .add_sized(
                                        [140.0, 18.0],
                                        egui::Slider::new(&mut volume, 0.0..=1.0)
                                            .show_value(false),
                                    )
                                    .changed()
                                {
                                    self.set_volume(volume);
                                }
                            });
                        });

                        ui.add_space(14.0);

                        // Play mode: repeat one / repeat list / play once.
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                for mode in [
                                    PlayMode::RepeatOne,
                                    PlayMode::RepeatAll,
                                    PlayMode::PlayOnce,
                                ] {
                                    if ui
                                        .selectable_label(self.play_mode() == mode, mode.label())
                                        .clicked()
                                    {
                                        self.set_play_mode(mode);
                                    }
                                }
                            });
                        });
                    });
            });
        });
    }
}

// as MM:SS
fn format_duration(duration: Duration) -> String {
    let total_seconds = duration.as_secs();
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{:02}:{:02}", minutes, seconds)
}
