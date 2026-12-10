use egui::{Align2, Color32, FontId, Id, Key, Order, Rect, Sense, Vec2, ViewportCommand};

use super::{ViewerAction, ViewerContent, ViewerSession};

impl ViewerSession {
    /// Draw the whole viewer (image + floating toolbar) and consume input.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.ensure_loaded(ctx);
        self.handle_keys(ctx);
        self.update_window_title(ctx);
        self.draw(ui, ctx);
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let name = self.file_name();
        if self.title.as_deref() != Some(name.as_str()) {
            ctx.send_viewport_cmd(ViewportCommand::Title(format!("{name} — RPGM Viewer")));
            self.title = Some(name);
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let (prev, next, fit, close) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft)
                    || i.key_pressed(Key::ArrowUp)
                    || i.key_pressed(Key::PageUp),
                i.key_pressed(Key::ArrowRight)
                    || i.key_pressed(Key::ArrowDown)
                    || i.key_pressed(Key::PageDown)
                    || i.key_pressed(Key::Space),
                i.key_pressed(Key::F),
                i.key_pressed(Key::Escape),
            )
        });

        if close {
            self.action = Some(ViewerAction::Close);
        }
        if prev {
            self.step(-1);
        }
        if next {
            self.step(1);
        }
        if fit {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            Color32::from_rgb(17, 17, 19),
        );

        self.handle_zoom_and_pan(&response, ctx);

        let image_info = match &self.content {
            Some(ViewerContent::Image(image)) => {
                Some((image.texture.id(), image.texture.size_vec2()))
            }
            _ => None,
        };

        let mut pending_action = None;

        match &self.content {
            Some(ViewerContent::Image(_)) => {
                if let Some((texture_id, tex_size)) = image_info {
                    if tex_size.x > 0.0 && tex_size.y > 0.0 {
                        // Shrink big pictures to fit, but never blow small
                        // sprites up past 100% (they are pixel art).
                        let fit = (rect.width() / tex_size.x)
                            .min(rect.height() / tex_size.y)
                            .min(1.0);
                        self.fit_scale = fit;
                        let size = tex_size * (fit * self.zoom);
                        let image_rect = Rect::from_center_size(rect.center() + self.pan, size);
                        ui.painter().image(
                            texture_id,
                            image_rect,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
            }
            Some(ViewerContent::Audio) => {
                pending_action = self.draw_message(
                    ui,
                    &rect,
                    "这是音频素材，查看器模式只显示图片",
                    "该文件是 OGG / M4A 音频，请在完整界面里播放",
                    Some("用完整界面打开"),
                );
            }
            Some(ViewerContent::Failed(err)) => {
                pending_action =
                    self.draw_message(ui, &rect, "无法显示该文件", err, Some("用完整界面打开"));
            }
            None => {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "载入中…",
                    FontId::proportional(18.0),
                    Color32::from_gray(200),
                );
            }
        }

        if let Some(action) = pending_action {
            self.action = Some(action);
        }

        self.draw_toolbar(ctx, rect);
    }

    /// Wheel / pinch zoom (anchored at the pointer) and drag panning.
    fn handle_zoom_and_pan(&mut self, response: &egui::Response, ctx: &egui::Context) {
        if response.double_clicked() {
            let actual_zoom = if self.fit_scale > 0.0 {
                1.0 / self.fit_scale
            } else {
                1.0
            };
            self.zoom = if (self.zoom - 1.0).abs() < 0.01 {
                actual_zoom
            } else {
                1.0
            };
            self.pan = Vec2::ZERO;
        }

        if response.dragged() {
            self.pan += response.drag_delta();
        }

        if response.hovered() {
            let (scroll, pinch) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let mut factor = 1.0_f32;
            if scroll.abs() > 0.5 {
                factor *= 1.0 + scroll * 0.002;
            }
            if (pinch - 1.0).abs() > 0.001 {
                factor *= pinch;
            }
            if (factor - 1.0).abs() > 0.0001 {
                let old_zoom = self.zoom;
                let new_zoom = (old_zoom * factor).clamp(0.02, 64.0);
                let applied = new_zoom / old_zoom;
                if let Some(pointer) = response.hover_pos() {
                    let center = response.rect.center();
                    let offset = pointer - center;
                    self.pan = offset * (1.0 - applied) + self.pan * applied;
                }
                self.zoom = new_zoom;
            }
        }
    }

    fn draw_message(
        &self,
        ui: &mut egui::Ui,
        rect: &Rect,
        title: &str,
        detail: &str,
        button: Option<&str>,
    ) -> Option<ViewerAction> {
        let center = rect.center();
        {
            let painter = ui.painter();
            painter.text(
                center - Vec2::new(0.0, 26.0),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(20.0),
                Color32::from_gray(235),
            );
            painter.text(
                center,
                Align2::CENTER_CENTER,
                detail,
                FontId::proportional(14.0),
                Color32::from_gray(170),
            );
        }

        let button_label = button?;
        let mut opened_full = false;
        egui::Area::new(Id::new("viewer_message_button"))
            .order(Order::Foreground)
            .fixed_pos(center + Vec2::new(-64.0, 26.0))
            .show(ui.ctx(), |ui| {
                if ui.button(button_label).clicked() {
                    opened_full = true;
                }
            });

        if opened_full {
            Some(ViewerAction::OpenFull(self.path.clone()))
        } else {
            None
        }
    }

    fn draw_toolbar(&mut self, ctx: &egui::Context, rect: Rect) {
        let mut prev = false;
        let mut next = false;
        let mut fit = false;
        let mut actual = false;
        let mut full = false;
        let mut close = false;

        let position = self.index + 1;
        let total = self.siblings.len();
        let percent = (self.fit_scale * self.zoom * 100.0).round().max(1.0) as i32;
        let info = format!("{}   {}/{}   {}%", self.file_name(), position, total, percent);

        egui::Area::new(Id::new("viewer_toolbar"))
            .order(Order::Foreground)
            .fixed_pos(rect.left_top() + Vec2::new(10.0, 10.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(150))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.style_mut().visuals.override_text_color =
                                Some(Color32::from_gray(235));
                            if ui.button("上一张").on_hover_text("←").clicked() {
                                prev = true;
                            }
                            if ui.button("下一张").on_hover_text("→").clicked() {
                                next = true;
                            }
                            ui.separator();
                            if ui.button("适应窗口").on_hover_text("F").clicked() {
                                fit = true;
                            }
                            if ui.button("1:1").on_hover_text("双击画面切换").clicked() {
                                actual = true;
                            }
                            ui.separator();
                            ui.label(egui::RichText::new(info).monospace());
                            ui.separator();
                            if ui.button("完整界面").clicked() {
                                full = true;
                            }
                            if ui.button("关闭").on_hover_text("Esc").clicked() {
                                close = true;
                            }
                        });
                    });
            });

        if prev {
            self.step(-1);
        }
        if next {
            self.step(1);
        }
        if fit {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
        if actual {
            self.zoom = if self.fit_scale > 0.0 {
                1.0 / self.fit_scale
            } else {
                1.0
            };
            self.pan = Vec2::ZERO;
        }
        if full {
            self.action = Some(ViewerAction::OpenFull(self.path.clone()));
        }
        if close {
            self.action = Some(ViewerAction::Close);
        }
    }
}
