use egui::{Align2, Color32, FontId, Id, Key, Order, Rect, Sense, Vec2, ViewportCommand};

use super::{Screen, ViewerAction, ViewerContent, ViewerSession};

const TILE_GAP: f32 = 10.0;
const LABEL_H: f32 = 18.0;

impl ViewerSession {
    /// Draw the viewer (gallery grid or single picture) and consume input.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.poll_thumbnails(ctx);
        self.ensure_loaded(ctx);
        self.update_window_title(ctx);

        match self.screen {
            Screen::Gallery => {
                self.handle_gallery_keys(ctx);
                self.draw_gallery(ui, ctx);
            }
            Screen::Single => {
                self.handle_single_keys(ctx);
                self.draw_single(ui, ctx);
            }
        }
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let title = match self.screen {
            Screen::Gallery => format!("{} — RPGM Viewer", self.folder_name()),
            Screen::Single => format!("{} — RPGM Viewer", self.file_name()),
        };
        if self.title.as_deref() != Some(title.as_str()) {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = Some(title);
        }
    }

    // ---------------------------------------------------------------- gallery

    fn handle_gallery_keys(&mut self, ctx: &egui::Context) {
        let (left, right, up, down, open, close, bigger, smaller, select_all, shift) =
            ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowLeft),
                    i.key_pressed(Key::ArrowRight),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
                    i.key_pressed(Key::Minus),
                    (i.modifiers.alt || i.modifiers.ctrl || i.modifiers.command)
                        && i.key_pressed(Key::A),
                    i.modifiers.shift,
                )
            });

        let count = self.siblings.len();
        let columns = self.columns.max(1);

        if select_all {
            self.select_all();
        }

        if count > 0 {
            let mut target = None;
            if left {
                target = Some(self.focus.saturating_sub(1));
            }
            if right && self.focus + 1 < count {
                target = Some(self.focus + 1);
            }
            if up {
                target = Some(self.focus.saturating_sub(columns));
            }
            if down {
                target = Some((self.focus + columns).min(count - 1));
            }
            if let Some(target) = target {
                if shift {
                    self.select_range_to(target);
                } else {
                    self.select_only(target);
                }
            }
            if open {
                self.activate_index(self.focus);
            }
        }

        if close {
            self.action = Some(ViewerAction::Close);
        }
        if bigger {
            self.tile_size = (self.tile_size * 1.2).min(320.0);
        }
        if smaller {
            self.tile_size = (self.tile_size / 1.2).max(72.0);
        }
    }

    /// Activate a gallery tile with the mouse or Enter.  Audio and encrypted
    /// video leave the lightweight gallery for their full-interface players;
    /// images continue to open in the zoomable single-picture screen.
    fn activate_index(&mut self, index: usize) {
        let Some(path) = self.siblings.get(index).cloned() else {
            return;
        };
        if crate::components::audio::is_audio_path(&path) {
            self.action = Some(ViewerAction::PlayAudio(path));
            return;
        }
        if crate::components::video::is_video_path(&path) {
            let playlist = self
                .siblings
                .iter()
                .filter(|candidate| crate::components::video::is_video_path(candidate))
                .cloned()
                .collect();
            self.action = Some(ViewerAction::PlayVideo {
                path,
                playlist,
                folder: self.folder.clone(),
            });
            return;
        }
        self.open_single(index);
    }

    fn draw_gallery(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::ZERO, Color32::from_rgb(17, 17, 19));

        let total = self.siblings.len();
        if total == 0 {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "这个文件夹里没有可查看的文件",
                FontId::proportional(18.0),
                Color32::from_gray(200),
            );
            self.draw_gallery_toolbar(ctx, rect);
            return;
        }

        let tile = self.tile_size;
        let cell = tile + TILE_GAP;
        let columns = (((rect.width() - TILE_GAP) / cell).floor() as usize).max(1);
        self.columns = columns;

        let rows = total.div_ceil(columns);
        let row_height = tile + LABEL_H + TILE_GAP;

        let textures: Vec<Option<egui::TextureHandle>> =
            (0..total).map(|index| self.thumb(index).cloned()).collect();
        let names: Vec<String> = self
            .siblings
            .iter()
            .map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default()
            })
            .collect();

        // Audio and encrypted video share the grid with pictures.  Audio gets
        // a note icon; videos get a real first-frame thumbnail from the
        // embedded FFmpeg and a small play badge.
        let audio: Vec<bool> = self
            .siblings
            .iter()
            .map(|path| crate::components::audio::is_audio_path(path))
            .collect();
        let video: Vec<bool> = self
            .siblings
            .iter()
            .map(|path| crate::components::video::is_video_path(path))
            .collect();

        let focus = self.focus;
        let scroll_selected = self.scroll_selected;
        self.scroll_selected = false;

        let mut clicked = None;
        let mut visible: Vec<usize> = Vec::new();

        // Leave room for the floating toolbar so it never covers the first row.
        ui.add_space(48.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("viewer_gallery_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, row_height, rows, |ui, row_range| {
                for row in row_range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TILE_GAP;
                        for column in 0..columns {
                            let index = row * columns + column;
                            if index >= total {
                                break;
                            }
                            visible.push(index);

                            let (tile_rect, response) = ui.allocate_exact_size(
                                egui::vec2(tile, tile + LABEL_H),
                                Sense::click(),
                            );
                            let painter = ui.painter();

                            let is_selected = self.is_selected(index);
                            let background = if is_selected {
                                Color32::from_rgb(58, 44, 92)
                            } else if index == focus {
                                Color32::from_rgb(44, 38, 64)
                            } else if response.hovered() {
                                Color32::from_rgb(36, 32, 48)
                            } else {
                                Color32::from_rgb(25, 25, 30)
                            };
                            painter.rect_filled(tile_rect, egui::CornerRadius::same(6), background);

                            let inner = Rect::from_min_size(
                                tile_rect.min + Vec2::splat(6.0),
                                egui::vec2(tile - 12.0, tile - 12.0),
                            );

                            match &textures[index] {
                                Some(texture) => {
                                    let size = texture.size_vec2();
                                    if size.x > 0.0 && size.y > 0.0 {
                                        let scale =
                                            (inner.width() / size.x).min(inner.height() / size.y);
                                        painter.image(
                                            texture.id(),
                                            Rect::from_center_size(inner.center(), size * scale),
                                            Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            Color32::WHITE,
                                        );
                                    }
                                }
                                None => {
                                    painter.text(
                                        inner.center(),
                                        Align2::CENTER_CENTER,
                                        if audio[index] {
                                            "🎵"
                                        } else if video[index] {
                                            "▶"
                                        } else {
                                            "…"
                                        },
                                        FontId::proportional(16.0),
                                        Color32::from_gray(110),
                                    );
                                }
                            }

                            if video[index] {
                                let badge = inner.right_bottom() - Vec2::splat(14.0);
                                painter.circle_filled(
                                    badge,
                                    10.5,
                                    Color32::from_rgba_unmultiplied(8, 12, 18, 205),
                                );
                                painter.add(egui::Shape::convex_polygon(
                                    vec![
                                        badge + Vec2::new(-3.0, -5.2),
                                        badge + Vec2::new(5.6, 0.0),
                                        badge + Vec2::new(-3.0, 5.2),
                                    ],
                                    Color32::from_rgb(0x60, 0xCD, 0xFF),
                                    egui::Stroke::NONE,
                                ));
                            }

                            painter.text(
                                egui::pos2(tile_rect.center().x, tile_rect.bottom() - LABEL_H * 0.5),
                                Align2::CENTER_CENTER,
                                truncate_name(&names[index], 20),
                                FontId::proportional(11.0),
                                if is_selected {
                                    Color32::from_gray(245)
                                } else {
                                    Color32::from_gray(185)
                                },
                            );

                            if response.clicked() {
                                let (ctrl, shift) = ui.input(|i| {
                                    (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift)
                                });
                                if ctrl {
                                    // Ctrl+click toggles one tile.
                                    self.toggle_selection(index);
                                } else if shift {
                                    // Shift+click selects a range.
                                    self.select_range_to(index);
                                } else if video[index] {
                                    // A movie tile behaves like a play button:
                                    // one click hands it to the right-hand
                                    // player (no second click / Enter needed).
                                    clicked = Some(index);
                                } else if is_selected && self.selection_len() == 1 {
                                    // Clicking the only selected tile again opens it.
                                    clicked = Some(index);
                                } else {
                                    self.select_only(index);
                                }
                            }
                            if response.double_clicked() {
                                clicked = Some(index);
                            }
                            if index == focus && scroll_selected {
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                            if response.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                        }
                    });
                }
            });

        let thumbnail_indices: Vec<usize> = visible
            .into_iter()
            .filter(|index| !audio.get(*index).copied().unwrap_or(false))
            .collect();
        self.request_thumbnails(&thumbnail_indices);

        if let Some(index) = clicked {
            self.activate_index(index);
            return;
        }

        self.draw_gallery_toolbar(ctx, rect);
    }

    fn draw_gallery_toolbar(&mut self, ctx: &egui::Context, rect: Rect) {
        let mut open_folder = false;
        let mut smaller = false;
        let mut bigger = false;
        let mut save_selected = false;
        let mut full = false;
        let mut close = false;

        let selected_count = self.selection_len();
        let selected_images = self.selected_sources().len();
        let info = format!(
            "{}   共 {} 个   已选 {}",
            self.folder_name(),
            self.siblings.len(),
            selected_count
        );

        egui::Area::new(Id::new("viewer_gallery_toolbar"))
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
                            if ui.button("打开文件夹…").clicked() {
                                open_folder = true;
                            }
                            ui.separator();
                            if ui.button("缩小").on_hover_text("-").clicked() {
                                smaller = true;
                            }
                            if ui.button("放大").on_hover_text("+").clicked() {
                                bigger = true;
                            }
                            ui.separator();
                            ui.label(egui::RichText::new(info).monospace());
                            if ui
                                .small_button("全选 (Alt+A)")
                                .on_hover_text("选中网格里的所有图片、音频和视频")
                                .clicked()
                            {
                                self.select_all();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    selected_images > 0,
                                    egui::Button::new(format!("另存所选 ({selected_images})")),
                                )
                                .on_hover_text("把选中的图片解密后另存为 PNG")
                                .clicked()
                            {
                                save_selected = true;
                            }
                            if ui.button("完整界面").clicked() {
                                full = true;
                            }
                            if ui.button("关闭").on_hover_text("Esc").clicked() {
                                close = true;
                            }
                        });
                    });
            });

        if open_folder {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                self.open_folder(folder);
            }
        }
        if smaller {
            self.tile_size = (self.tile_size / 1.2).max(72.0);
        }
        if bigger {
            self.tile_size = (self.tile_size * 1.2).min(320.0);
        }
        if save_selected {
            let sources = self.selected_sources();
            if !sources.is_empty() {
                self.action = Some(ViewerAction::SaveBatch(sources));
            }
        }
        if full {
            self.action = Some(ViewerAction::OpenFull(self.folder.clone()));
        }
        if close {
            self.action = Some(ViewerAction::Close);
        }
    }

    // ----------------------------------------------------------------- single

    fn handle_single_keys(&mut self, ctx: &egui::Context) {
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
            if self.from_gallery {
                self.back_to_gallery();
            } else {
                self.action = Some(ViewerAction::Close);
            }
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

    fn draw_single(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            Color32::from_rgb(17, 17, 19),
        );

        // Opened from the tile grid: right click goes back to the grid.
        if response.secondary_clicked() && self.from_gallery {
            self.back_to_gallery();
            return;
        }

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
                if self
                    .draw_message(
                        ui,
                        &rect,
                        "这是音频素材",
                        "这是 OGG / M4A 音频，可以直接播放",
                        Some("播放"),
                    )
                    .is_some()
                {
                    pending_action = Some(ViewerAction::PlayAudio(self.path.clone()));
                }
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

        self.draw_single_toolbar(ctx, rect);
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

    fn draw_single_toolbar(&mut self, ctx: &egui::Context, rect: Rect) {
        let mut prev = false;
        let mut next = false;
        let mut fit = false;
        let mut actual = false;
        let mut gallery = false;
        let mut full = false;
        let mut save = false;
        let mut close = false;

        let position = self.index + 1;
        let total = self.siblings.len();
        let percent = (self.fit_scale * self.zoom * 100.0).round().max(1.0) as i32;
        let info = format!("{}   {}/{}   {}%", self.file_name(), position, total, percent);
        let can_go_back = self.from_gallery;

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
                            if can_go_back && ui.button("← 网格").on_hover_text("Esc").clicked() {
                                gallery = true;
                            }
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
                            if ui
                                .button("另存")
                                .on_hover_text("把当前图片另存为 PNG")
                                .clicked()
                            {
                                save = true;
                            }
                            if !can_go_back && ui.button("网格").clicked() {
                                gallery = true;
                            }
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
        if gallery {
            self.back_to_gallery();
        }
        if save {
            self.action = Some(ViewerAction::SaveImage(self.path.clone()));
        }
        if full {
            self.action = Some(ViewerAction::OpenFull(self.path.clone()));
        }
        if close {
            self.action = Some(ViewerAction::Close);
        }
    }
}

/// Keep tile captions short; the full name is shown in the single view title.
fn truncate_name(name: &str, max_chars: usize) -> String {
    let count = name.chars().count();
    if count <= max_chars {
        return name.to_owned();
    }
    let mut shortened: String = name.chars().take(max_chars.saturating_sub(1)).collect();
    shortened.push('…');
    shortened
}

