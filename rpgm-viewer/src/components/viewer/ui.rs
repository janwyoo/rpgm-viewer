use egui::{Align2, Color32, FontId, Id, Key, Order, Rect, Sense, Vec2, ViewportCommand};
use std::time::{Duration, Instant};

use super::{
    ImageSequence, Screen, SequenceFrame, ViewerAction, ViewerContent, ViewerSession,
    SEQUENCE_FPS_OPTIONS,
};
use crate::components::asset_io::MediaKind;
use crate::theme;

const TILE_GAP: f32 = 10.0;
const LABEL_H: f32 = 18.0;

// Image-only hover navigation.  The hit zones are deliberately wider than
// the visible circles so moving from the image edge onto a button never
// flickers between shown and hidden.
const IMAGE_NAV_RADIUS: f32 = 23.0;
const IMAGE_NAV_EDGE_INSET: f32 = 46.0;
const IMAGE_NAV_HOT_WIDTH: f32 = 116.0;
const IMAGE_NAV_TOP_CLEARANCE: f32 = 96.0;

// Rubber-band selection on empty gallery space.
const MARQUEE_DRAG_THRESHOLD: f32 = 4.0;
const MARQUEE_EDGE_ZONE: f32 = 56.0;
const MARQUEE_MAX_SCROLL_SPEED: f32 = 1050.0;

// Shared metrics for the picture-sequence control bar only.  Every button, the
// custom FPS box and the frame readout use the same height, radius and gap so
// the extra input sits naturally beside the existing playback controls.
const SEQUENCE_CONTROL_HEIGHT: f32 = 30.0;
const SEQUENCE_CONTROL_RADIUS: u8 = 9;
const SEQUENCE_CONTROL_GAP: f32 = 6.0;
const SEQUENCE_FPS_INPUT_WIDTH: f32 = 52.0;
const SEQUENCE_FPS_PRESET_MIN_WIDTH: f32 = 34.0;

/// What one frame of the sequence control bar asked the caller to do.
#[derive(Default)]
struct SequenceControlActions {
    toggle_play: bool,
    previous_frame: bool,
    next_frame: bool,
    toggle_loop: bool,
    chosen_fps: Option<u32>,
    fps_edited: bool,
    fps_finished: bool,
}

/// Laid-out rectangles, used by headless tests to check the shared control metrics.
struct SequenceControlRects {
    previous: Rect,
    play: Rect,
    next: Rect,
    loop_toggle: Rect,
    fps_presets: Vec<Rect>,
    fps_input: Rect,
    frame_readout: Rect,
}

impl SequenceControlRects {
    fn empty() -> Self {
        Self {
            previous: Rect::NOTHING,
            play: Rect::NOTHING,
            next: Rect::NOTHING,
            loop_toggle: Rect::NOTHING,
            fps_presets: Vec::new(),
            fps_input: Rect::NOTHING,
            frame_readout: Rect::NOTHING,
        }
    }
}

#[derive(Clone, Copy)]
enum ContextCommand {
    Open,
    PlaySequence,
    SaveCurrent,
    SaveAs,
    SaveBatch,
    SelectAll,
}

impl ViewerSession {
    /// Draw the viewer (gallery grid or single picture) and consume input.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.poll_thumbnails(ctx);
        self.update_window_title(ctx);
        // The same right-click / Escape return contract applies to pictures.
        // Audio and video call this before painting their reusable players.
        if self.return_requested(ctx) {
            return;
        }
        self.ensure_loaded(ctx);

        match self.screen {
            Screen::Gallery => {
                self.handle_gallery_keys(ctx);
                self.draw_gallery(ui, ctx);
            }
            Screen::Single => {
                self.handle_single_keys(ctx);
                self.draw_single(ui, ctx);
            }
            Screen::Sequence => {
                self.handle_sequence_keys(ctx);
                self.draw_sequence(ui, ctx);
            }
        }
    }

    pub(crate) fn update_window_title(&mut self, ctx: &egui::Context) {
        let title = match self.screen {
            Screen::Gallery => format!("{} — RPGM Viewer", self.folder_name()),
            Screen::Single => format!("{} — RPGM Viewer", self.file_name()),
            Screen::Sequence => "图片循环播放 — RPGM Viewer".to_string(),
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
            self.scroll_selected = true;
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
                // Keyboard navigation keeps the focused tile visible. Mouse
                // selection deliberately does not move the grid.
                self.scroll_selected = true;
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

    /// Activate a gallery tile with double-click or Enter.  All three media
    /// kinds open in the same independent viewer while this live grid session
    /// (scroll, selection and thumbnails) stays in memory behind it.
    fn activate_index(&mut self, index: usize) {
        self.open_single(index);
    }

    fn draw_gallery(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        let studio = theme::studio();
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::ZERO, studio.canvas);

        let total = self.siblings.len();
        if total == 0 {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "这个文件夹里没有可查看的文件",
                FontId::proportional(18.0),
                studio.tile_text,
            );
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
        let mut visible_rects: Vec<(usize, Rect)> = Vec::new();
        let mut context_focus = None;
        let mut context_command: Option<(usize, ContextCommand)> = None;
        let menu_selected_count = self.selection_len();
        let menu_selected_images = self.selected_sources().len();
        let marquee_was_active = self
            .marquee
            .as_ref()
            .is_some_and(|marquee| marquee.active);
        let (
            pointer_down,
            pointer_pressed,
            pointer_pos,
            press_origin,
            ctrl_or_command,
        ) = ctx.input(|input| {
            (
                input.pointer.primary_down(),
                input.pointer.primary_pressed(),
                input.pointer.latest_pos(),
                input.pointer.press_origin(),
                input.modifiers.ctrl || input.modifiers.command,
            )
        });
        // Context menus / other egui popups are foreground layers; never start
        // a rubber-band behind them when their overlay happens to cover grid.
        let pointer_over_area = ctx.any_popup_open();

        // Edge auto-scroll.  Time-based velocity keeps it steady at any
        // refresh rate; the scroll area below receives the next clamped offset.
        let now = Instant::now();
        let mut auto_scroll_y = None;
        let mut auto_scrolling = false;
        if marquee_was_active && pointer_down {
            let previous_offset = self.gallery_scroll.y;
            let viewport = self.gallery_inner_rect;
            if let Some(marquee) = self.marquee.as_mut() {
                let dt = now
                    .saturating_duration_since(marquee.last_scroll_tick)
                    .as_secs_f32()
                    .min(0.05);
                marquee.last_scroll_tick = now;
                if let Some(pos) = pointer_pos {
                    let delta = marquee_scroll_delta(pos, viewport, dt);
                    if delta.abs() > 0.001 {
                        auto_scroll_y = Some((previous_offset + delta).max(0.0));
                        auto_scrolling = true;
                    }
                }
            }
        }
        if auto_scrolling {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        // Leave room for the floating toolbar so it never covers the first row.
        ui.add_space(48.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut scroll_area = egui::ScrollArea::vertical()
            .id_salt("viewer_gallery_scroll")
            .auto_shrink([false, false]);
        if let Some(offset) = self.restore_scroll.take() {
            // Restore the exact offset captured before opening the viewer.
            scroll_area = scroll_area.vertical_scroll_offset(offset.y);
        }
        if let Some(offset_y) = auto_scroll_y {
            scroll_area = scroll_area.vertical_scroll_offset(offset_y);
        }
        let scroll_output = scroll_area.show_rows(ui, row_height, rows, |ui, row_range| {
                // Center the whole column grid as one block inside the actual
                // scroll viewport.  Every row uses the same inset (including
                // a shorter last row), so columns stay aligned.  This only
                // advances the row cursor; tile size, TILE_GAP, row height,
                // column count and item order are untouched.
                let horizontal_inset = centered_grid_inset(ui.available_width(), columns, tile);
                for row in row_range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TILE_GAP;
                        ui.add_space(horizontal_inset);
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
                            visible_rects.push((index, tile_rect));
                            let painter = ui.painter();

                            let is_selected = self.is_selected(index);
                            let background = if is_selected {
                                studio.tile_selected
                            } else if index == focus {
                                studio.tile_focus
                            } else if response.hovered() {
                                studio.tile_hover
                            } else {
                                studio.tile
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
                                        if theme::is_light() {
                                            Color32::from_rgb(122, 109, 146)
                                        } else {
                                            Color32::from_gray(110)
                                        },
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
                                    studio.accent,
                                    egui::Stroke::NONE,
                                ));
                            }

                            painter.text(
                                egui::pos2(tile_rect.center().x, tile_rect.bottom() - LABEL_H * 0.5),
                                Align2::CENTER_CENTER,
                                truncate_name(&names[index], 20),
                                FontId::proportional(11.0),
                                if is_selected {
                                    studio.tile_text_selected
                                } else {
                                    studio.tile_text
                                },
                            );

                            if response.clicked() {
                                let (ctrl, shift) = ui.input(|i| {
                                    (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift)
                                });
                                let plain_double = response.double_clicked() && !ctrl && !shift;
                                if ctrl {
                                    self.toggle_selection(index);
                                } else if shift {
                                    self.select_range_to(index);
                                } else if plain_double {
                                    // Second click of a double-click: activation
                                    // below decides what opens; do not collapse
                                    // a preserved multi-selection here.
                                } else if is_selected && self.selection_len() > 1 {
                                    // Keep a multi-selection intact: this may be
                                    // the first click of a double-click on one
                                    // of the selected tiles.
                                } else {
                                    self.select_only(index);
                                }
                            }
                            let plain_double_click = ui.input(|i| {
                                !(i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift)
                            });
                            if response.double_clicked() && plain_double_click {
                                clicked = Some(index);
                            }
                            if response.secondary_clicked() && !is_selected {
                                context_focus = Some(index);
                            }
                            let kind = if audio[index] {
                                MediaKind::Audio
                            } else if video[index] {
                                MediaKind::Video
                            } else {
                                MediaKind::Image
                            };
                            response.context_menu(|ui| {
                                ui.set_min_width(210.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {}",
                                        kind.noun(),
                                        truncate_name(&names[index], 24)
                                    ))
                                    .strong(),
                                );
                                ui.separator();
                                if ui.button(kind.action_label()).clicked() {
                                    context_command = Some((index, ContextCommand::Open));
                                    ui.close();
                                }
                                if kind == MediaKind::Image && menu_selected_images >= 2 {
                                    if ui
                                        .button(format!("循环播放所选 ({menu_selected_images})"))
                                        .on_hover_text("按网格顺序连续播放选中的图片")
                                        .clicked()
                                    {
                                        context_command =
                                            Some((index, ContextCommand::PlaySequence));
                                        ui.close();
                                    }
                                }
                                if ui.button(format!("保存{}", kind.noun())).clicked() {
                                    context_command = Some((index, ContextCommand::SaveCurrent));
                                    ui.close();
                                }
                                if ui.button(format!("另存{}为…", kind.noun())).clicked() {
                                    context_command = Some((index, ContextCommand::SaveAs));
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(
                                        menu_selected_count > 0,
                                        egui::Button::new(format!(
                                            "批量保存所选 ({menu_selected_count})…"
                                        )),
                                    )
                                    .clicked()
                                {
                                    context_command = Some((index, ContextCommand::SaveBatch));
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("全选").clicked() {
                                    context_command = Some((index, ContextCommand::SelectAll));
                                    ui.close();
                                }
                            });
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
        let gallery_offset = scroll_output.state.offset;
        let gallery_inner_rect = scroll_output.inner_rect;
        self.gallery_scroll = gallery_offset;
        self.gallery_inner_rect = gallery_inner_rect;

        let thumbnail_indices: Vec<usize> = visible
            .into_iter()
            .filter(|index| !audio.get(*index).copied().unwrap_or(false))
            .collect();
        self.request_thumbnails(&thumbnail_indices);

        // ------------------------------------------------ rubber-band selection
        // Content coordinates = screen position - viewport origin + scroll
        // offset.  The anchor stays fixed to its tile when edge scrolling moves
        // the viewport.  While the primary button is held the outline is purely
        // visual: tiles keep their original selected/unselected appearance.
        // Every laid-out tile's content rectangle is remembered so the release
        // can hit-test the one final outline, including rows that auto-scroll
        // has already carried out of the viewport.
        let screen_to_content = gallery_offset - gallery_inner_rect.min.to_vec2();
        let mut marquee_commit: Option<(
            std::collections::BTreeSet<usize>,
            std::collections::BTreeSet<usize>,
        )> = None;
        if let Some(marquee) = self.marquee.as_mut() {
            for (index, screen_rect) in &visible_rects {
                marquee
                    .seen_rects
                    .insert(*index, screen_rect.translate(screen_to_content));
            }
            if !marquee.active && pointer_down {
                if let Some(pos) = pointer_pos {
                    if (pos - marquee.origin_screen).length() >= MARQUEE_DRAG_THRESHOLD {
                        marquee.active = true;
                        marquee.last_scroll_tick = Instant::now();
                    }
                }
            }
            if marquee.active {
                if let Some(pos) = pointer_pos {
                    let current = pos - gallery_inner_rect.min + gallery_offset;
                    marquee.current_content = egui::pos2(current.x, current.y);
                }
            }
            if !pointer_down {
                // Commit once, on release.  An active drag uses only the
                // tiles intersecting the final rectangle, never the path that
                // was crossed earlier.  A blank click below the drag threshold
                // has no hits: it clears a normal selection or preserves the
                // Ctrl/Command baseline, like a click on empty Explorer space.
                let hits = if marquee.active {
                    let sweep =
                        Rect::from_two_pos(marquee.origin_content, marquee.current_content);
                    marquee_final_hits(sweep, &marquee.seen_rects)
                } else {
                    std::collections::BTreeSet::new()
                };
                let next =
                    marquee_selection_result(&marquee.baseline, &hits, marquee.additive);
                marquee_commit = Some((next, hits));
            }
        }

        // Translucent feedback rectangle, clipped to the scroll viewport.
        if let Some(marquee) = self.marquee.as_ref() {
            if marquee.active && pointer_down {
                if let Some(pos) = pointer_pos {
                    let origin_now = egui::pos2(
                        gallery_inner_rect.min.x + marquee.origin_content.x - gallery_offset.x,
                        gallery_inner_rect.min.y + marquee.origin_content.y - gallery_offset.y,
                    );
                    let feedback = Rect::from_two_pos(origin_now, pos).intersect(gallery_inner_rect);
                    if feedback.is_positive() {
                        let painter = ctx.layer_painter(egui::LayerId::new(
                            Order::Foreground,
                            Id::new("viewer_gallery_marquee"),
                        ));
                        let (marquee_fill, marquee_edge) = if theme::is_light() {
                            (
                                Color32::from_rgba_unmultiplied(103, 73, 190, 44),
                                Color32::from_rgba_unmultiplied(83, 55, 162, 235),
                            )
                        } else {
                            (
                                Color32::from_rgba_unmultiplied(86, 199, 255, 42),
                                Color32::from_rgba_unmultiplied(125, 221, 255, 235),
                            )
                        };
                        painter.rect_filled(
                            feedback,
                            egui::CornerRadius::same(2),
                            marquee_fill,
                        );
                        painter.rect_stroke(
                            feedback,
                            egui::CornerRadius::same(2),
                            egui::Stroke::new(
                                1.5,
                                marquee_edge,
                            ),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
            }
        }

        // The release frame is the only place the gallery selection changes.
        // Ordinary drag replaces it with the final footprint; Ctrl/Command
        // toggles that footprint against the selection captured at press time.
        let mut selection_changed = false;
        if let Some((next, hits)) = marquee_commit {
            self.marquee = None;
            let focus = next
                .iter()
                .next_back()
                .or_else(|| hits.iter().next_back())
                .copied();
            if next != self.selection {
                self.selection = next;
            }
            if let Some(focus) = focus {
                self.focus = focus;
                self.anchor = focus;
            }
            selection_changed = true;
        }

        // Only a primary press beginning on empty gallery viewport starts a
        // candidate.  Presses on a tile, the floating toolbar, scrollbar or a
        // foreground popup/window never enter this path, so double-click
        // activation and right-click menus remain conflict-free.  The press
        // only records the starting corner and baseline; it never clears or
        // otherwise edits the live selection.
        if pointer_pressed && pointer_down && self.marquee.is_none() && !pointer_over_area {
            if let Some(origin) = press_origin {
                let on_tile = visible_rects
                    .iter()
                    .any(|(_, tile_rect)| tile_rect.contains(origin));
                if gallery_inner_rect.contains(origin) && !on_tile {
                    let additive = ctrl_or_command;
                    let baseline = if additive {
                        self.selection.clone()
                    } else {
                        std::collections::BTreeSet::new()
                    };
                    let start = origin - gallery_inner_rect.min + gallery_offset;
                    let origin_content = egui::pos2(start.x, start.y);
                    self.marquee = Some(super::GalleryMarquee {
                        origin_content,
                        origin_screen: origin,
                        additive,
                        baseline,
                        seen_rects: std::collections::HashMap::new(),
                        current_content: origin_content,
                        active: false,
                        last_scroll_tick: now,
                    });
                }
            }
        }
        if selection_changed {
            ctx.request_repaint();
        }

        if let Some(index) = context_focus {
            self.select_only_in_place(index);
        }
        if let Some((index, command)) = context_command {
            let path = self.siblings[index].clone();
            match command {
                ContextCommand::Open => {
                    self.activate_index(index);
                    return;
                }
                ContextCommand::PlaySequence => {
                    self.start_sequence(ctx);
                    return;
                }
                ContextCommand::SaveCurrent => {
                    self.action = Some(ViewerAction::SaveCurrent(path));
                    return;
                }
                ContextCommand::SaveAs => {
                    self.action = Some(ViewerAction::SaveImageAs(path));
                    return;
                }
                ContextCommand::SaveBatch => {
                    let sources = self.selected_media();
                    if !sources.is_empty() {
                        self.action = Some(ViewerAction::SaveBatch(sources));
                    }
                    return;
                }
                ContextCommand::SelectAll => {
                    self.select_all();
                    return;
                }
            }
        }

        if let Some(index) = clicked {
            self.activate_index(index);
            return;
        }

    }

    fn draw_gallery_toolbar(&mut self, ctx: &egui::Context, rect: Rect) {
        let mut open_folder = false;
        let mut smaller = false;
        let mut bigger = false;
        let mut save_selected = false;
        let mut play_sequence = false;
        let mut full = false;

        let selected_count = self.selection_len();
        let selected_media = self.selection_len();
        let selected_images = self.selected_sources().len();
        let info = format!(
            "{}   共 {} 个   已选 {}",
            self.folder_name(),
            self.siblings.len(),
            selected_count
        );
        let studio = theme::studio();

        egui::Area::new(Id::new("viewer_gallery_toolbar"))
            .order(Order::Foreground)
            .fixed_pos(rect.left_top() + Vec2::new(10.0, 10.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(studio.toolbar_fill)
                    .stroke(egui::Stroke::new(1.0, studio.toolbar_stroke))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.style_mut().visuals.override_text_color =
                                Some(studio.overlay_text);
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
                                    selected_media > 0,
                                    egui::Button::new(format!("批量保存所选 ({selected_media})")),
                                )
                                .on_hover_text("把选中的图片、音频、视频解密后批量保存到所选文件夹")
                                .clicked()
                            {
                                save_selected = true;
                            }
                            if ui
                                .add_enabled(
                                    selected_images >= 2,
                                    egui::Button::new("循环播放"),
                                )
                                .on_hover_text(format!(
                                    "按网格顺序循环播放选中的图片（当前选中 {} 张，至少需要 2 张）",
                                    selected_images
                                ))
                                .clicked()
                            {
                                play_sequence = true;
                            }
                            if ui.button("完整界面").clicked() {
                                full = true;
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
            let sources = self.selected_media();
            if !sources.is_empty() {
                self.action = Some(ViewerAction::SaveBatch(sources));
            }
        }
        if play_sequence {
            self.start_sequence(ctx);
        }
        if full {
            self.action = Some(ViewerAction::OpenFull(self.folder.clone()));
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
            if self.from_gallery {
                self.step_in_kind(-1);
            } else {
                self.step(-1);
            }
        }
        if next {
            if self.from_gallery {
                self.step_in_kind(1);
            } else {
                self.step(1);
            }
        }
        if fit {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
    }

    // -------------------------------------------------------------- sequence

    fn handle_sequence_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (play_pause, previous, next, loop_toggle) = ctx.input(|input| {
            (
                input.key_pressed(Key::Space),
                input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::ArrowUp),
                input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::ArrowDown),
                input.key_pressed(Key::L),
            )
        });
        let Some(sequence) = self.sequence.as_mut() else {
            return;
        };
        if play_pause {
            sequence.toggle_playing();
            ctx.request_repaint();
        }
        if previous {
            sequence.previous_frame();
            ctx.request_repaint();
        }
        if next {
            sequence.next_frame();
            ctx.request_repaint();
        }
        if loop_toggle {
            sequence.toggle_looping();
            ctx.request_repaint();
        }
    }

    /// Independent picture-sequence preview.  Frames were decoded and uploaded
    /// once by `start_sequence`; this function only swaps cached textures on an
    /// `Instant`-based schedule and draws very light egui overlays.  There is
    /// no decoder thread, file timer or per-frame allocation/cache lookup.
    fn draw_sequence(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        let studio = theme::studio();
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            studio.canvas,
        );
        let Some(sequence) = self.sequence.as_mut() else {
            return;
        };
        let now = Instant::now();
        sequence.advance_at(now);
        let total = sequence.len();
        let current = sequence.current.min(total.saturating_sub(1));
        let playing = sequence.playing;
        let looping = sequence.looping;
        let fps = sequence.fps;
        if playing {
            let remaining = sequence
                .frame_duration()
                .saturating_sub(sequence.accumulator)
                .max(Duration::from_millis(1));
            ctx.request_repaint_after(remaining);
        }

        // Keep the picture away from both floating bars.  Each cached frame is
        // fitted independently: aspect ratio is preserved for portrait,
        // landscape and mixed-size sequences; transparent RGBA blends over the
        // neutral dark canvas.  The image is drawn directly from its already
        // uploaded TextureHandle, so changing frames performs no I/O.
        let display_area = Rect::from_min_max(
            egui::pos2(rect.left() + 24.0, rect.top() + 86.0),
            egui::pos2(rect.right() - 24.0, rect.bottom() - 94.0),
        );
        let painter = ui.painter_at(rect);
        if total == 0 || display_area.width() <= 0.0 || display_area.height() <= 0.0 {
            return;
        }
        match sequence.frame(current) {
            Some(SequenceFrame::Ready(frame)) => {
                let texture_size = frame.texture.size_vec2();
                if texture_size.x > 0.0 && texture_size.y > 0.0 {
                    let scale = (display_area.width() / texture_size.x)
                        .min(display_area.height() / texture_size.y);
                    let image_size = texture_size * scale.max(0.0001);
                    let image_rect = Rect::from_center_size(display_area.center(), image_size);
                    painter.image(
                        frame.texture.id(),
                        image_rect,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
            Some(SequenceFrame::Failed(error)) => {
                painter.text(
                    display_area.center() - Vec2::new(0.0, 12.0),
                    Align2::CENTER_CENTER,
                    format!("第 {} 帧无法显示", current + 1),
                    FontId::proportional(20.0),
                    studio.overlay_text,
                );
                painter.text(
                    display_area.center() + Vec2::new(0.0, 18.0),
                    Align2::CENTER_CENTER,
                    error,
                    FontId::proportional(14.0),
                    studio.tile_text,
                );
            }
            None => {}
        }

        let mut fps_draft = sequence.fps_input.clone();
        let (actions, _controls) = draw_sequence_controls(
            ctx,
            &studio,
            playing,
            looping,
            fps,
            current,
            total,
            &mut fps_draft,
        );
        let SequenceControlActions {
            toggle_play,
            previous_frame,
            next_frame,
            toggle_loop,
            chosen_fps,
            fps_edited,
            fps_finished,
        } = actions;

        if let Some(sequence) = self.sequence.as_mut() {
            if fps_edited {
                sequence.edit_fps_input(&fps_draft);
                ctx.request_repaint();
            }
            if fps_finished {
                sequence.finish_fps_input();
            }
            if toggle_play {
                sequence.toggle_playing();
                ctx.request_repaint();
            }
            if previous_frame {
                sequence.previous_frame();
                ctx.request_repaint();
            }
            if next_frame {
                sequence.next_frame();
                ctx.request_repaint();
            }
            if toggle_loop {
                sequence.toggle_looping();
                ctx.request_repaint();
            }
            if let Some(new_fps) = chosen_fps {
                sequence.set_fps(new_fps);
                ctx.request_repaint();
            }
        }
    }

    fn draw_single(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        let studio = theme::studio();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            studio.canvas,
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
                    studio.tile_text,
                );
            }
        }

        if let Some(action) = pending_action {
            self.action = Some(action);
        }

        if matches!(self.content, Some(ViewerContent::Image(_))) {
            self.draw_image_hover_navigation(ctx, rect);
        }
    }

    /// Windows 11 Photos style edge navigation for the independent picture
    /// viewer.  Only the side under the pointer is shown; the middle of the
    /// picture and the top toolbar are dead zones.  The circle sits just inside
    /// the corresponding edge and is translucent, so it does not hide the
    /// subject.  Geometry follows the live viewer rect on every frame, which
    /// also covers window resizes, zoom/pan and fullscreen/maximized windows.
    fn draw_image_hover_navigation(&mut self, ctx: &egui::Context, rect: Rect) {
        let studio = theme::studio();
        let same_kind_count = self
            .siblings
            .iter()
            .filter(|path| MediaKind::of_path(path) == Some(MediaKind::Image))
            .count();
        if same_kind_count <= 1 {
            return;
        }
        let Some(pointer) = ctx.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        let usable_top = rect.top() + IMAGE_NAV_TOP_CLEARANCE;
        let usable_bottom = rect.bottom() - 14.0;
        if pointer.y < usable_top || pointer.y > usable_bottom {
            return;
        }
        // A narrow vertical strip on each side, never the central image area.
        let side: isize = if pointer.x >= rect.left()
            && pointer.x <= rect.left() + IMAGE_NAV_HOT_WIDTH
            && pointer.x < rect.center().x
        {
            -1
        } else if pointer.x <= rect.right()
            && pointer.x >= rect.right() - IMAGE_NAV_HOT_WIDTH
            && pointer.x > rect.center().x
        {
            1
        } else {
            return;
        };

        let center_y = rect.center().y.clamp(
            usable_top + IMAGE_NAV_RADIUS,
            (usable_bottom - IMAGE_NAV_RADIUS).max(usable_top + IMAGE_NAV_RADIUS),
        );
        let center = egui::pos2(
            if side < 0 {
                rect.left() + IMAGE_NAV_EDGE_INSET
            } else {
                rect.right() - IMAGE_NAV_EDGE_INSET
            },
            center_y,
        );
        let area_id = if side < 0 {
            "viewer_image_nav_left"
        } else {
            "viewer_image_nav_right"
        };
        let clicked = egui::Area::new(Id::new(area_id))
            .order(Order::Foreground)
            .fixed_pos(center - Vec2::splat(IMAGE_NAV_RADIUS))
            .show(ctx, |ui| {
                let (hit_rect, response) = ui.allocate_exact_size(
                    Vec2::splat(IMAGE_NAV_RADIUS * 2.0),
                    Sense::click(),
                );
                // response.hovered is authoritative for clicks; the geometric
                // fallback makes the first shown frame immediately highlighted.
                let hovered = response.hovered()
                    || (pointer - hit_rect.center()).length() <= IMAGE_NAV_RADIUS;
                let (fill, outline, glyph) = if hovered {
                    if theme::is_light() {
                        (
                            Color32::from_rgba_unmultiplied(83, 55, 162, 240),
                            studio.accent,
                            Color32::WHITE,
                        )
                    } else {
                        (
                            Color32::from_rgba_unmultiplied(19, 63, 86, 238),
                            Color32::from_rgb(96, 205, 255),
                            Color32::WHITE,
                        )
                    }
                } else {
                    (
                        Color32::from_rgba_unmultiplied(38, 50, 64, 180),
                        Color32::from_rgba_unmultiplied(240, 247, 252, 72),
                        Color32::from_rgba_unmultiplied(248, 250, 252, 235),
                    )
                };
                let painter = ui.painter();
                let c = hit_rect.center();
                painter.circle_filled(c, IMAGE_NAV_RADIUS, fill);
                painter.circle_stroke(
                    c,
                    IMAGE_NAV_RADIUS,
                    egui::Stroke::new(if hovered { 1.6 } else { 1.0 }, outline),
                );
                let direction = if side < 0 { -1.0 } else { 1.0 };
                // Clean vector chevron, mirrored for the right edge.
                painter.add(egui::Shape::line(
                    vec![
                        c + Vec2::new(-direction * 4.2, -9.5),
                        c + Vec2::new(direction * 5.0, 0.0),
                        c + Vec2::new(-direction * 4.2, 9.5),
                    ],
                    egui::Stroke::new(2.6, glyph),
                ));
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if side < 0 {
                        "上一张图片（←）"
                    } else {
                        "下一张图片（→）"
                    })
            })
            .inner
            .clicked();
        if clicked {
            if self.from_gallery {
                self.step_in_kind(side);
            } else {
                self.step(side);
            }
            ctx.request_repaint();
        }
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
        let studio = theme::studio();
        {
            let painter = ui.painter();
            painter.text(
                center - Vec2::new(0.0, 26.0),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(20.0),
                studio.overlay_text,
            );
            painter.text(
                center,
                Align2::CENTER_CENTER,
                detail,
                FontId::proportional(14.0),
                studio.tile_text,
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

    pub(super) fn draw_single_toolbar(&mut self, ctx: &egui::Context, rect: Rect) {
        let mut fit = false;
        let mut actual = false;
        let mut gallery = false;
        let mut full = false;
        let mut save_current = false;
        let mut save_as = false;
        let mut save_batch = false;

        let kind = MediaKind::of_path(&self.path).unwrap_or(MediaKind::Image);
        let noun = kind.noun();
        let position = self.index + 1;
        let total = self.siblings.len();
        let selected_count = self.selection_len();
        let percent = (self.fit_scale * self.zoom * 100.0).round().max(1.0) as i32;
        // One layout for all media; only the type-specific fields/menus change.
        let info = if kind == MediaKind::Image {
            format!("{}   {}/{}   {}%", self.file_name(), position, total, percent)
        } else {
            format!("{noun} · {}   {}/{}", self.file_name(), position, total)
        };
        let can_go_back = self.from_gallery;
        let quick_label = format!("保存{noun}");
        let as_label = format!("{noun}另存为…");
        let batch_label = format!("批量保存所选 ({selected_count})…");
        let quick_tip = match kind {
            MediaKind::Image => "把当前图片解密为 PNG，保存到 下载\\RPGMViewer导出\\图片",
            MediaKind::Audio => "把当前音频解密为普通 OGG/M4A 等原格式，保存到 下载\\RPGMViewer导出\\音频",
            MediaKind::Video => "把当前视频解密为普通 WebM 等原格式，保存到 下载\\RPGMViewer导出\\视频",
        };
        let studio = theme::studio();

        egui::Area::new(Id::new("viewer_toolbar"))
            .order(Order::Foreground)
            .fixed_pos(rect.left_top() + Vec2::new(10.0, 10.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(studio.toolbar_fill)
                    .stroke(egui::Stroke::new(1.0, studio.toolbar_stroke))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.style_mut().visuals.override_text_color =
                                Some(studio.overlay_text);
                            if can_go_back
                                && ui
                                    .button("← 网格")
                                    .on_hover_text("返回之前的网格（Esc 或右键单击）")
                                    .clicked()
                            {
                                gallery = true;
                            }
                            if kind == MediaKind::Image {
                                ui.separator();
                                if ui.button("适应窗口").on_hover_text("F").clicked() {
                                    fit = true;
                                }
                                if ui.button("1:1").on_hover_text("双击画面切换").clicked() {
                                    actual = true;
                                }
                            }
                            ui.separator();
                            ui.label(egui::RichText::new(info).monospace());
                            ui.separator();
                            if ui.button(quick_label).on_hover_text(quick_tip).clicked() {
                                save_current = true;
                            }
                            if ui
                                .button(as_label)
                                .on_hover_text(format!("选择位置，把当前{noun}解密后另存为普通文件"))
                                .clicked()
                            {
                                save_as = true;
                            }
                            if ui
                                .add_enabled(
                                    selected_count > 0,
                                    egui::Button::new(batch_label),
                                )
                                .on_hover_text(format!(
                                    "把网格中保留的 {} 个选中项按各自格式批量保存",
                                    selected_count
                                ))
                                .clicked()
                            {
                                save_batch = true;
                            }
                            if !can_go_back && ui.button("网格").clicked() {
                                gallery = true;
                            }
                            if ui.button("完整界面").clicked() {
                                full = true;
                            }
                        });
                    });
            });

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
        if save_current {
            self.action = Some(ViewerAction::SaveCurrent(self.path.clone()));
        }
        if save_as {
            self.action = Some(ViewerAction::SaveImageAs(self.path.clone()));
        }
        if save_batch {
            let sources = self.selected_media();
            if !sources.is_empty() {
                self.action = Some(ViewerAction::SaveBatch(sources));
            }
        }
        if full {
            self.action = Some(ViewerAction::OpenFull(self.path.clone()));
        }
    }
}

/// Draw the complete picture-sequence control bar in its own foreground area.
/// This is the only place the playback/FPS widgets are styled; no global style
/// or other screen is touched.  The returned rectangles are also used by the
/// headless layout tests to guard shared sizing and ordering.
fn draw_sequence_controls(
    ctx: &egui::Context,
    studio: &theme::Studio,
    playing: bool,
    looping: bool,
    fps: u32,
    current: usize,
    total: usize,
    fps_draft: &mut String,
) -> (SequenceControlActions, SequenceControlRects) {
    let mut actions = SequenceControlActions::default();
    let mut controls = SequenceControlRects::empty();
    egui::Area::new(Id::new("viewer_sequence_controls"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -16.0))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(studio.controls_fill)
                .stroke(egui::Stroke::new(1.0, studio.controls_stroke))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.style_mut().visuals.override_text_color = Some(studio.control_text);
                        ui.spacing_mut().item_spacing.x = SEQUENCE_CONTROL_GAP;
                        ui.spacing_mut().interact_size.y = SEQUENCE_CONTROL_HEIGHT;
                        let control_size = Vec2::new(0.0, SEQUENCE_CONTROL_HEIGHT);

                        let previous = ui
                            .add(egui::Button::new("上一帧").min_size(control_size))
                            .on_hover_text("←");
                        controls.previous = previous.rect;
                        if previous.clicked() {
                            actions.previous_frame = true;
                        }

                        let play_label = if playing { "暂停" } else { "播放" };
                        let play_button = egui::Button::new(
                            egui::RichText::new(play_label)
                                .strong()
                                .color(studio.accent_ink),
                        )
                        .fill(studio.control_selected_fill)
                        .min_size(control_size);
                        let play = ui
                            .add(play_button)
                            .on_hover_text("空格键播放/暂停");
                        controls.play = play.rect;
                        if play.clicked() {
                            actions.toggle_play = true;
                        }

                        let next = ui
                            .add(egui::Button::new("下一帧").min_size(control_size))
                            .on_hover_text("→");
                        controls.next = next.rect;
                        if next.clicked() {
                            actions.next_frame = true;
                        }
                        ui.separator();

                        let loop_label = if looping { "循环：开" } else { "循环：关" };
                        let loop_button = egui::Button::new(loop_label)
                            .fill(if looping {
                                studio.secondary_active_fill
                            } else {
                                studio.secondary_fill
                            })
                            .min_size(control_size);
                        let looping_response = ui
                            .add(loop_button)
                            .on_hover_text("切换是否循环播放（L）");
                        controls.loop_toggle = looping_response.rect;
                        if looping_response.clicked() {
                            actions.toggle_loop = true;
                        }
                        ui.separator();

                        ui.label("FPS");
                        for option in SEQUENCE_FPS_OPTIONS {
                            let selected = option == fps;
                            let button = if selected {
                                egui::Button::new(
                                    egui::RichText::new(option.to_string())
                                        .strong()
                                        .color(studio.accent_ink),
                                )
                                .fill(studio.control_selected_fill)
                            } else {
                                egui::Button::new(option.to_string()).fill(studio.control_fill)
                            }
                            .min_size(Vec2::new(
                                SEQUENCE_FPS_PRESET_MIN_WIDTH,
                                SEQUENCE_CONTROL_HEIGHT,
                            ));
                            let response = ui
                                .add(button)
                                .on_hover_text(format!("{} 帧/秒", option));
                            controls.fps_presets.push(response.rect);
                            if response.clicked() {
                                actions.chosen_fps = Some(option);
                            }
                        }

                        // Custom integer FPS, immediately to the right of the unchanged presets.
                        // Digits apply on every edit; playback keeps its last valid rate while the
                        // box is transiently empty or contains invalid text.
                        let fps_edit = egui::TextEdit::singleline(fps_draft)
                            .id(Id::new("viewer_sequence_custom_fps"))
                            .desired_width(SEQUENCE_FPS_INPUT_WIDTH)
                            .char_limit(6)
                            .horizontal_align(egui::Align::Center)
                            .font(egui::TextStyle::Button)
                            .text_color(studio.control_text)
                            .background_color(studio.control_fill)
                            // TextEdit derives its height from the line box plus
                            // vertical margin.  Seven px above and eight below
                            // give the same 30 px outer height as every button
                            // and the readout; six px sides keep the centered
                            // value clear of the rounded border.
                            .margin(egui::Margin {
                                left: 6,
                                right: 6,
                                top: 7,
                                bottom: 8,
                            });
                        let fps_edit_response = ui.add(fps_edit).on_hover_text(format!(
                            "自定义帧率：输入 {}–{} 的整数，输入即生效",
                            super::SEQUENCE_MIN_FPS,
                            super::SEQUENCE_MAX_FPS
                        ));
                        controls.fps_input = fps_edit_response.rect;
                        if fps_edit_response.changed() {
                            actions.fps_edited = true;
                        }
                        if fps_edit_response.lost_focus()
                            || (fps_edit_response.has_focus()
                                && ui.input(|input| input.key_pressed(Key::Enter)))
                        {
                            actions.fps_finished = true;
                        }
                        ui.separator();

                        // Static readout styled like its neighbouring controls.  The explicit
                        // themed colour is intentional: the monospace counter must follow the
                        // deep/light surface palette rather than inherit an unrelated default.
                        let frame_readout = egui::Button::new(
                            egui::RichText::new(format!("第 {} / {} 帧", current + 1, total))
                                .monospace()
                                .strong()
                                .color(studio.control_text),
                        )
                        .fill(studio.control_fill)
                        .corner_radius(egui::CornerRadius::same(SEQUENCE_CONTROL_RADIUS))
                        .min_size(Vec2::new(0.0, SEQUENCE_CONTROL_HEIGHT))
                        .sense(Sense::hover());
                        let readout = ui.add(frame_readout).on_hover_text("当前帧 / 总帧数");
                        controls.frame_readout = readout.rect;
                    });
                });
        });
    (actions, controls)
}

/// Left padding that centers a complete (fixed-column) thumbnail grid inside
/// the available row width.  Only the position of the whole block changes;
/// tile widths and the TILE_GAP between columns remain untouched, and both
/// side gutters receive the same share of any free space.
fn centered_grid_inset(available_width: f32, columns: usize, tile: f32) -> f32 {
    let columns = columns.max(1);
    let grid_width = columns as f32 * tile + (columns - 1) as f32 * TILE_GAP;
    ((available_width - grid_width) * 0.5).max(0.0)
}

/// Signed pixels to scroll for a rubber-band pointer position.  The outer
/// 56 px on each side ramps smoothly up to full speed; continuing beyond the
/// viewport gives a modest extra boost (capped at 1.5x).
fn marquee_scroll_delta(pointer: egui::Pos2, viewport: Rect, dt_seconds: f32) -> f32 {
    if dt_seconds <= 0.0 || viewport.height() <= 1.0 {
        return 0.0;
    }
    let zone = MARQUEE_EDGE_ZONE.min(viewport.height() * 0.24).max(1.0);
    let top_edge = viewport.top() + zone;
    let bottom_edge = viewport.bottom() - zone;
    let strength = if pointer.y < top_edge {
        -((top_edge - pointer.y) / zone).clamp(0.0, 1.5)
    } else if pointer.y > bottom_edge {
        ((pointer.y - bottom_edge) / zone).clamp(0.0, 1.5)
    } else {
        0.0
    };
    // Small deadband avoids requesting repaints for sub-pixel jitter.
    strength * MARQUEE_MAX_SCROLL_SPEED * dt_seconds
}

/// Tiles intersecting the final release outline.  `seen_rects` holds content
/// coordinates, so the result is independent of the pointer path and includes
/// rows that were scrolled out of the viewport before the button was released.
fn marquee_final_hits(
    sweep: Rect,
    seen_rects: &std::collections::HashMap<usize, egui::Rect>,
) -> std::collections::BTreeSet<usize> {
    seen_rects
        .iter()
        .filter_map(|(index, rect)| sweep.intersects(*rect).then_some(*index))
        .collect()
}

/// Normal rubber-band drag replaces the selection with the tiles intersecting
/// the final outline.  Ctrl/Command-drag treats those final tiles as a
/// symmetric difference of the selection that existed at press time:
/// unselected become selected, selected become unselected, and untouched
/// baseline tiles stay untouched.
fn marquee_selection_result(
    baseline: &std::collections::BTreeSet<usize>,
    hits: &std::collections::BTreeSet<usize>,
    additive: bool,
) -> std::collections::BTreeSet<usize> {
    if additive {
        baseline.symmetric_difference(hits).copied().collect()
    } else {
        hits.clone()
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

#[cfg(test)]
mod marquee_tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn marquee_normal_replaces_but_ctrl_toggles_against_baseline() {
        let baseline: BTreeSet<usize> = [0, 2, 4].into_iter().collect();
        let hits: BTreeSet<usize> = [2, 3, 4, 5, 6].into_iter().collect();
        assert_eq!(
            marquee_selection_result(&baseline, &hits, false),
            hits,
            "ordinary drag selects exactly the swept tiles"
        );
        let toggled = marquee_selection_result(&baseline, &hits, true);
        assert_eq!(toggled, [0, 3, 5, 6].into_iter().collect());
        assert!(!toggled.contains(&2) && !toggled.contains(&4), "already selected swept tiles are cancelled");
        assert!(toggled.contains(&0), "untouched baseline selection survives Ctrl drag");
        assert!(toggled.contains(&3) && toggled.contains(&5) && toggled.contains(&6));

        let blank = BTreeSet::new();
        assert_eq!(
            marquee_selection_result(&baseline, &blank, false),
            blank,
            "a plain blank click clears on release"
        );
        assert_eq!(
            marquee_selection_result(&baseline, &blank, true),
            baseline,
            "a Ctrl blank click keeps the original selection"
        );
    }

    fn single_row_tiles() -> std::collections::HashMap<usize, Rect> {
        // Four 40 px tiles with 20 px gutters.  x=110 is empty space between B and C.
        [0usize, 1, 2, 3]
            .into_iter()
            .map(|index| {
                let left = index as f32 * 60.0;
                (
                    index,
                    Rect::from_min_size(egui::pos2(left, 10.0), egui::vec2(40.0, 60.0)),
                )
            })
            .collect()
    }

    #[test]
    fn marquee_release_uses_only_the_final_outline_not_tiles_crossed_on_the_way() {
        let seen = single_row_tiles();
        let origin = egui::pos2(110.0, 12.0);
        // The pointer wandered right to x=230 (over C and D), then returned to x=70.
        let final_pointer = egui::pos2(70.0, 12.0);
        let sweep = Rect::from_two_pos(origin, final_pointer);
        let hits = marquee_final_hits(sweep, &seen);
        assert_eq!(
            hits,
            [1].into_iter().collect::<BTreeSet<_>>(),
            "only tile B lies in the final rectangle"
        );
        for passed_through in [2usize, 3] {
            assert!(
                !hits.contains(&passed_through),
                "tile {passed_through} was passed on the way but is outside the final outline"
            );
        }
        let previous: BTreeSet<usize> = [0, 2].into_iter().collect();
        assert_eq!(
            marquee_selection_result(&previous, &hits, false),
            hits,
            "release replaces the old selection with the final footprint only"
        );
    }

    #[test]
    fn marquee_release_counts_scrolled_rows_but_not_outside_the_final_outline() {
        // Three rows of three tiles; the top row has already left the viewport.
        let mut seen = std::collections::HashMap::new();
        for row in 0..3 {
            for column in 0..3 {
                let index = row * 3 + column;
                seen.insert(
                    index,
                    Rect::from_min_size(
                        egui::pos2(column as f32 * 60.0, row as f32 * 100.0),
                        egui::vec2(40.0, 50.0),
                    ),
                );
            }
        }
        let sweep = Rect::from_two_pos(egui::pos2(20.0, 120.0), egui::pos2(150.0, 160.0));
        assert_eq!(
            marquee_final_hits(sweep, &seen),
            [3, 4, 5].into_iter().collect::<BTreeSet<_>>(),
            "the final outline covers the middle row and excludes rows above and below it"
        );
    }

    fn headless_gallery(count: usize) -> ViewerSession {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rpgm-viewer-marquee-ui-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for index in 0..count {
            std::fs::write(dir.join(format!("tile_{index:02}.png_")), b"stub").unwrap();
        }
        let mut session = ViewerSession::from_folder(dir);
        session.from_gallery = true;
        session
    }

    fn run_gallery_frame(
        ctx: &egui::Context,
        session: &mut ViewerSession,
        time: f64,
        events: Vec<egui::Event>,
    ) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let ui_ctx = ctx.clone();
        let mut output = ctx.run_ui(input, |ui| {
            session.draw_gallery(ui, &ui_ctx);
        });
        // This is a headless unit test with no renderer to upload the font atlas.
        output.textures_delta.clear();
    }

    fn primary_event(pos: egui::Pos2, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        }
    }

    /// Geometry of the first row laid out by draw_gallery in the 1000x800 test viewport.
    struct GalleryGeometry {
        left: f32,
        top: f32,
        cell: f32,
    }

    impl GalleryGeometry {
        fn new(session: &ViewerSession) -> Self {
            assert_eq!(session.screen, Screen::Gallery);
            assert_eq!(session.gallery_scroll, egui::Vec2::ZERO);
            assert!(session.columns >= 7, "the test drag needs at least seven columns");
            let viewport = session.gallery_inner_rect;
            let inset = centered_grid_inset(viewport.width(), session.columns, session.tile_size);
            Self {
                left: viewport.left() + inset,
                top: viewport.top(),
                cell: session.tile_size + TILE_GAP,
            }
        }

        /// A point inside a tile: column, row and offsets from that tile's top-left corner.
        fn tile(&self, column: usize, row: usize, dx: f32, dy: f32) -> egui::Pos2 {
            egui::pos2(
                self.left + column as f32 * self.cell + dx,
                self.top + row as f32 * (session_row_height(self.cell)) + dy,
            )
        }

        /// Center of the 10 px gutter between `column` and `column + 1`, inside row 0.
        fn gutter_after(&self, column: usize) -> egui::Pos2 {
            let tile = self.cell - TILE_GAP;
            self.tile(column, 0, tile + TILE_GAP * 0.5, 40.0)
        }
    }

    fn session_row_height(cell: f32) -> f32 {
        let tile = cell - TILE_GAP;
        tile + LABEL_H + TILE_GAP
    }

    #[test]
    fn held_drag_draws_only_an_outline_and_release_commits_the_final_footprint() {
        let mut session = headless_gallery(35);
        let ctx = egui::Context::default();
        let none = egui::Modifiers::default();
        run_gallery_frame(&ctx, &mut session, 0.0, vec![]);
        let geometry = GalleryGeometry::new(&session);
        let origin = geometry.gutter_after(1);
        let wandered_right = geometry.tile(4, 0, 50.0, 40.0);
        let final_pointer = geometry.tile(1, 0, 30.0, 40.0);

        session.select_only(0);
        let before = session.selection.clone();
        assert_eq!(before, [0].into_iter().collect::<BTreeSet<_>>());

        run_gallery_frame(
            &ctx,
            &mut session,
            0.016,
            vec![egui::Event::PointerMoved(origin), primary_event(origin, true, none)],
        );
        assert_eq!(session.selection, before, "press on blank space keeps the selection");
        assert!(session.marquee.as_ref().is_some_and(|marquee| !marquee.active));

        // Move right across columns 2, 3 and 4.  Nothing may be selected yet.
        run_gallery_frame(&ctx, &mut session, 0.032, vec![egui::Event::PointerMoved(wandered_right)]);
        assert!(session.marquee.as_ref().is_some_and(|marquee| marquee.active));
        assert_eq!(session.selection, before, "tiles passed under the held drag are not selected live");
        assert_eq!(session.focus, 0);

        // Return left.  The final outline only covers tile 1; the old selection is still untouched.
        run_gallery_frame(&ctx, &mut session, 0.048, vec![egui::Event::PointerMoved(final_pointer)]);
        assert_eq!(session.selection, before, "the old selection stays visible until release");

        run_gallery_frame(
            &ctx,
            &mut session,
            0.064,
            vec![egui::Event::PointerButton {
                pos: final_pointer,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: none,
            }],
        );
        assert!(session.marquee.is_none(), "release ends the drag");
        assert_eq!(
            session.selection,
            [1].into_iter().collect::<BTreeSet<_>>(),
            "release selects exactly the final outline and drops the old selection"
        );
        for passed in [2usize, 3, 4] {
            assert!(!session.is_selected(passed), "tile {passed} was passed on the way but is outside the final outline");
        }
        assert_eq!(session.focus, 1);
        assert_eq!(session.anchor, 1);
    }

    #[test]
    fn ctrl_drag_keeps_baseline_while_held_then_toggles_only_the_final_footprint() {
        let mut session = headless_gallery(35);
        let ctx = egui::Context::default();
        let ctrl = egui::Modifiers { ctrl: true, ..Default::default() };
        run_gallery_frame(&ctx, &mut session, 0.0, vec![]);
        let geometry = GalleryGeometry::new(&session);
        let origin = geometry.gutter_after(0);
        let wandered_right = geometry.tile(5, 0, 50.0, 40.0);
        let final_pointer = geometry.tile(2, 0, 50.0, 40.0);

        session.select_only(0);
        session.toggle_selection(1);
        let before = session.selection.clone();
        assert_eq!(before, [0, 1].into_iter().collect::<BTreeSet<_>>());

        run_gallery_frame(
            &ctx,
            &mut session,
            0.016,
            vec![
                egui::Event::ModifiersChanged(ctrl),
                egui::Event::PointerMoved(origin),
                primary_event(origin, true, ctrl),
            ],
        );
        run_gallery_frame(&ctx, &mut session, 0.032, vec![egui::Event::PointerMoved(wandered_right)]);
        run_gallery_frame(&ctx, &mut session, 0.048, vec![egui::Event::PointerMoved(final_pointer)]);
        assert_eq!(
            session.selection, before,
            "Ctrl-drag keeps the original selection unchanged while the button is held"
        );
        assert!(session.marquee.as_ref().is_some_and(|marquee| marquee.active && marquee.additive));

        run_gallery_frame(
            &ctx,
            &mut session,
            0.064,
            vec![egui::Event::ModifiersChanged(ctrl), primary_event(final_pointer, false, ctrl)],
        );
        assert_eq!(
            session.selection,
            [0, 2].into_iter().collect::<BTreeSet<_>>(),
            "final footprint toggles tile 1 off and tile 2 on; untouched baseline 0 survives"
        );
        for passed in [3usize, 4, 5] {
            assert!(!session.is_selected(passed), "Ctrl-drag must not keep tiles merely passed on the way ({passed})");
        }
    }

    #[test]
    fn blank_click_commits_on_release_and_ctrl_blank_click_preserves_selection() {
        let mut session = headless_gallery(20);
        let ctx = egui::Context::default();
        let none = egui::Modifiers::default();
        let ctrl = egui::Modifiers { ctrl: true, ..Default::default() };
        run_gallery_frame(&ctx, &mut session, 0.0, vec![]);
        let geometry = GalleryGeometry::new(&session);
        let blank = geometry.gutter_after(1);

        session.select_only(0);
        run_gallery_frame(
            &ctx,
            &mut session,
            0.016,
            vec![egui::Event::PointerMoved(blank), primary_event(blank, true, none)],
        );
        assert!(session.is_selected(0), "pressing blank space does not clear until release");
        run_gallery_frame(&ctx, &mut session, 0.032, vec![primary_event(blank, false, none)]);
        assert_eq!(session.selection_len(), 0, "ordinary blank click clears on release");

        session.select_only(0);
        run_gallery_frame(
            &ctx,
            &mut session,
            0.048,
            vec![
                egui::Event::ModifiersChanged(ctrl),
                egui::Event::PointerMoved(blank),
                primary_event(blank, true, ctrl),
            ],
        );
        run_gallery_frame(
            &ctx,
            &mut session,
            0.064,
            vec![egui::Event::ModifiersChanged(ctrl), primary_event(blank, false, ctrl)],
        );
        assert_eq!(
            session.selection,
            [0].into_iter().collect::<BTreeSet<_>>(),
            "Ctrl blank click keeps the original selection"
        );
    }

    #[test]
    fn marquee_edge_scroll_ramps_both_directions_and_stops_in_middle() {
        let viewport = Rect::from_min_size(egui::pos2(0.0, 80.0), egui::vec2(1000.0, 650.0));
        let dt = 1.0 / 60.0;
        let top = marquee_scroll_delta(egui::pos2(100.0, viewport.top() + 1.0), viewport, dt);
        let bottom = marquee_scroll_delta(egui::pos2(100.0, viewport.bottom() - 1.0), viewport, dt);
        assert!(top < -10.0, "near top scrolls up quickly: {top}");
        assert!(bottom > 10.0, "near bottom scrolls down quickly: {bottom}");
        assert_eq!(marquee_scroll_delta(viewport.center(), viewport, dt), 0.0);
        let slow = marquee_scroll_delta(egui::pos2(100.0, viewport.bottom() - MARQUEE_EDGE_ZONE + 45.0), viewport, dt);
        assert!(slow > 0.0 && slow < bottom, "speed ramps toward the edge");
        let far_below = marquee_scroll_delta(egui::pos2(100.0, viewport.bottom() + 300.0), viewport, dt);
        assert!(
            far_below <= MARQUEE_MAX_SCROLL_SPEED * dt * 1.5 + 0.001,
            "boost is bounded"
        );
    }
}

#[cfg(test)]
mod gallery_layout_tests {
    use super::*;

    #[test]
    fn centered_grid_keeps_tile_size_gap_and_equal_side_gutters_at_every_width() {
        assert!((TILE_GAP - 10.0).abs() < f32::EPSILON);
        for tile in [72.0, 128.0, 153.6, 320.0] {
            for available in [900.0, 944.0, 960.0, 1024.0, 1187.0, 1440.0] {
                let columns = (((available - TILE_GAP) / (tile + TILE_GAP)).floor() as usize).max(1);
                let inset = centered_grid_inset(available, columns, tile);
                let positions: Vec<f32> = (0..columns)
                    .map(|column| inset + column as f32 * (tile + TILE_GAP))
                    .collect();
                for pair in positions.windows(2) {
                    assert!((pair[1] - pair[0] - (tile + TILE_GAP)).abs() < 0.001);
                }
                let grid_left = positions[0];
                let grid_right = positions[positions.len() - 1] + tile;
                let left_gutter = grid_left;
                let right_gutter = available - grid_right;
                assert!((left_gutter - right_gutter).abs() < 0.001);
                // Column count is the unchanged pre-centering formula; all
                // columns fit with room on both sides in supported windows.
                assert!(left_gutter >= 0.0 && right_gutter >= 0.0);
            }
        }
    }
}

#[cfg(test)]
mod sequence_control_tests {
    use super::*;

    fn layout_once() -> SequenceControlRects {
        let ctx = egui::Context::default();
        // Geometry is theme-independent.  Read (but do not mutate) the global
        // palette here so this test cannot race the theme palette unit test.
        let studio = theme::studio();
        let mut draft = "12".to_string();
        let mut captured = None;
        // The anchored Area learns its content width on the first pass and
        // settles on the next one, just like the live multi-frame app.
        for _ in 0..2 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                    ..Default::default()
                },
                |ui| {
                    captured = Some(draw_sequence_controls(
                        &ui.ctx().clone(),
                        &studio,
                        true,
                        true,
                        12,
                        0,
                        3,
                        &mut draft,
                    ).1);
                },
            );
            output.textures_delta.clear();
        }
        captured.unwrap()
    }

    #[test]
    fn fps_input_and_readout_share_the_existing_controls_size_radius_and_gaps() {
        let r = layout_once();
        let buttons = [r.previous, r.play, r.next, r.loop_toggle, r.frame_readout];
        for rect in buttons.into_iter().chain(r.fps_presets.iter().copied()).chain([r.fps_input]) {
            assert!((rect.height() - SEQUENCE_CONTROL_HEIGHT).abs() < 0.01, "{rect:?}");
            assert!((rect.top() - r.play.top()).abs() < 0.01, "{rect:?}");
            assert!((rect.bottom() - r.play.bottom()).abs() < 0.01, "{rect:?}");
        }
        assert_eq!(r.fps_presets.len(), SEQUENCE_FPS_OPTIONS.len());
        for rect in &r.fps_presets {
            assert!(rect.width() >= SEQUENCE_FPS_PRESET_MIN_WIDTH);
        }
        for pair in r.fps_presets.windows(2) {
            assert!((pair[1].left() - pair[0].right() - SEQUENCE_CONTROL_GAP).abs() < 0.01);
        }
        // The custom field sits immediately after the last unchanged preset,
        // with the same gap; the static readout follows it after a separator.
        let last_preset = r.fps_presets.last().copied().unwrap();
        assert!((r.fps_input.left() - last_preset.right() - SEQUENCE_CONTROL_GAP).abs() < 0.01);
        assert!((r.fps_input.width() - SEQUENCE_FPS_INPUT_WIDTH).abs() < 0.01);
        assert!(r.frame_readout.left() > r.fps_input.right());
        assert!(r.frame_readout.width() >= r.fps_input.width());
        assert!((r.play.left() - r.previous.right() - SEQUENCE_CONTROL_GAP).abs() < 0.01);
        assert!((r.next.left() - r.play.right() - SEQUENCE_CONTROL_GAP).abs() < 0.01);
    }
}
