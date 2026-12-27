use crate::components::{crypt_manager::CryptManager, file_browser::FileBrowser};
use crate::theme;

use super::ImageViewer;

impl ImageViewer {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        crypt_manager: &mut CryptManager,
        file_browser: &mut FileBrowser,
    ) {
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some((path, texture)) = &file_browser.current_image {
                egui::containers::Frame::new().show(ui, |ui| {
                    ui.with_layout(
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            let available_size = ui.available_size();
                            let texture_size = texture.size_vec2();
                            if texture_size.x <= 0.0 || texture_size.y <= 0.0 {
                                return;
                            }
                            let aspect_ratio = texture_size.x / texture_size.y;

                            let mut size = available_size;
                            if size.x * texture_size.y > size.y * texture_size.x {
                                size.x = size.y * aspect_ratio;
                            } else {
                                size.y = size.x / aspect_ratio;
                            }

                            ui.add(egui::Image::new(texture).fit_to_exact_size(size));
                        },
                    );
                });
            } else {
                // Startup blank state: exactly three elements, as one compact
                // group centered in the central area.  Colours come from the
                // active theme so both dark purple and light stay coherent.
                let accent = theme::primary_button();
                ui.vertical_centered(|ui| {
                    let text_color = ui.visuals().text_color();
                    let secondary_color = ui.visuals().widgets.noninteractive.fg_stroke.color;
                    // Optical centering: use the compact visual mass of the
                    // group rather than its full painted bounds, so the single
                    // bright CTA balances the lighter title/description above.
                    const GROUP_HEIGHT: f32 = 110.0;
                    ui.add_space(((ui.available_height() - GROUP_HEIGHT) * 0.5).max(24.0));

                    // 1. Short welcome title.
                    ui.label(
                        egui::RichText::new("欢迎使用 RPGMViewer")
                            .heading()
                            .strong()
                            .color(text_color),
                    );
                    ui.add_space(14.0);

                    // 2. One plain-language sentence describing what the app does.
                    ui.label(
                        egui::RichText::new(
                            "浏览、播放并导出 RPG Maker 游戏中的图片、音频与视频素材。",
                        )
                        .size(15.0)
                        .color(secondary_color),
                    );
                    ui.add_space(26.0);

                    // 3. The single prominent call to action.  Scope only this
                    // button so its filled primary style cannot leak elsewhere.
                    let response = ui
                        .scope(|ui| {
                            let widgets = &mut ui.style_mut().visuals.widgets;
                            widgets.inactive.bg_fill = accent.fill;
                            widgets.inactive.weak_bg_fill = accent.fill;
                            widgets.inactive.bg_stroke =
                                egui::Stroke::new(1.0, accent.stroke);
                            widgets.inactive.fg_stroke =
                                egui::Stroke::new(1.0, accent.text);

                            widgets.hovered.bg_fill = accent.hover;
                            widgets.hovered.weak_bg_fill = accent.hover;
                            widgets.hovered.bg_stroke =
                                egui::Stroke::new(1.0, accent.stroke);
                            widgets.hovered.fg_stroke =
                                egui::Stroke::new(1.0, accent.text);

                            widgets.active.bg_fill = accent.pressed;
                            widgets.active.weak_bg_fill = accent.pressed;
                            widgets.active.bg_stroke =
                                egui::Stroke::new(1.0, accent.stroke);
                            widgets.active.fg_stroke =
                                egui::Stroke::new(1.0, accent.text);

                            ui.add(
                                egui::Button::new(
                                    egui::RichText::new("打开游戏素材文件夹")
                                        .strong()
                                        .size(15.0)
                                        .color(accent.text),
                                )
                                .min_size(egui::vec2(260.0, 46.0))
                                .corner_radius(egui::CornerRadius::same(12)),
                            )
                        })
                        .inner;
                    if response.clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            crypt_manager.set_current_directory(path, Some(file_browser));
                        }
                    }
                });
            }
        });
    }
}
