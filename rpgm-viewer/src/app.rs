use std::path::{Path, PathBuf};

use log::{debug, trace, warn};

use crate::components::asset_io::{self, MediaKind};
use crate::components::audio::AudioState;
use crate::components::crypt_manager::CryptManager;
use crate::components::crypt_settings::ui::CryptSettingsWindow;
use crate::components::dropped_file::DroppedFile;
use crate::components::file_browser::FileBrowser;
use crate::components::image_viewer::ImageViewer;
use crate::components::logger;
use crate::components::ui_settings::UiSettings;
use crate::components::video::{self, VideoState};
use crate::components::viewer::{Screen, ViewerAction, ViewerSession};
use crate::theme;
use egui::Panel;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopToolbarAction {
    OpenFolder,
    OpenGallery,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolItem {
    OpenFolder,
    OpenGallery,
    SaveImage,
    BatchSave,
    CryptSettings,
    UiSettings,
    Theme,
    ZoomOut,
    ZoomIn,
    SelectAll,
    BatchSelected,
    PlaySequence,
    FullInterface,
    BackToGrid,
    FitWindow,
    ActualSize,
    SaveCurrent,
    SaveAs,
}

struct ToolEntry {
    item: Option<ToolItem>,
    text: String,
    enabled: bool,
    tip: Option<String>,
    group_start: bool,
}

impl ToolEntry {
    fn button(item: ToolItem, text: impl Into<String>, enabled: bool) -> Self {
        Self {
            item: Some(item),
            text: text.into(),
            enabled,
            tip: None,
            group_start: false,
        }
    }

    fn label(text: impl Into<String>) -> Self {
        Self {
            item: None,
            text: text.into(),
            enabled: true,
            tip: None,
            group_start: false,
        }
    }

    fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    fn group(mut self) -> Self {
        self.group_start = true;
        self
    }
}

/// Logical widths used only to decide whether the next toolbar button still
/// fits.  A small safety margin accounts for button stroke/rounding; actual
/// widgets are rendered by egui at their natural size, so labels are never
/// clipped or ellipsized by the layout decision.
fn toolbar_button_width(ui: &egui::Ui, text: &str, pad_x: f32) -> f32 {
    let font = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Button)
        .cloned()
        .unwrap_or_else(|| egui::FontId::proportional(13.0));
    let text_w = ui.ctx().fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE)
            .size()
            .x
    });
    text_w + pad_x * 2.0 + 5.0
}

fn toolbar_label_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Monospace)
        .cloned()
        .unwrap_or_else(|| egui::FontId::monospace(13.0));
    ui.ctx().fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE)
            .size()
            .x
    }) + 3.0
}

#[derive(serde::Deserialize, serde::Serialize, Default)]
#[serde(default)]
pub struct ImageViewerApp {
    crypt_settings: CryptManager,
    ui_settings: UiSettings,
    file_browser: FileBrowser,
    dropped_file: DroppedFile,
    image_viewer: ImageViewer,
    #[serde(skip)]
    viewer: Option<ViewerSession>,
    #[serde(skip)]
    export_rx: Option<std::sync::mpsc::Receiver<asset_io::ExportReport>>,
    #[serde(skip)]
    export_report: Option<asset_io::ExportReport>,
    #[serde(skip)]
    audio: AudioState,
    #[serde(skip)]
    video: VideoState,
    /// Which gallery item currently owns the app-level audio/video player in
    /// the lightweight independent viewer.  Cleared on return to the grid.
    #[serde(skip)]
    viewer_media_path: Option<PathBuf>,
    /// Persisted appearance preference: false = original dark purple theme,
    /// true = lavender light theme.  Session clearing never resets it.
    light_theme: bool,
}

impl ImageViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if let Some(storage) = cc.storage {
            let mut app: Self = eframe::get_value(storage, eframe::APP_KEY).unwrap_or_default();
            theme::apply(&cc.egui_ctx, app.light_theme);
            app.audio = AudioState::new();
            app.video = VideoState::default();
            if !app.ui_settings.keep_history {
                app.clear_session();
            }
            return app;
        }

        let mut app = Self::default();
        theme::apply(&cc.egui_ctx, app.light_theme);
        app.audio = AudioState::new();
        app.video = VideoState::default();
        app
    }

    /// Open a single file in the lightweight "image viewer" mode.
    ///
    /// This is what runs when the executable is started with a file argument
    /// (e.g. double-clicking an encrypted asset in Explorer). Audio files skip
    /// the viewer and start playing in the full UI instead.
    pub fn open_viewer(&mut self, path: PathBuf, ctx: &egui::Context) {
        if crate::components::audio::is_audio_path(&path) {
            self.play_audio_in_full_ui(&path, ctx);
            return;
        }
        if video::is_video_path(&path) {
            self.open_video_in_full_ui(&path, ctx);
            return;
        }
        self.viewer = Some(ViewerSession::from_file(path));
    }

    /// Open the full UI rooted at `path`'s folder and start playing it.
    fn play_audio_in_full_ui(&mut self, path: &Path, ctx: &egui::Context) {
        self.video.close(ctx);
        self.audio.set_fullscreen(false, ctx);
        let folder = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        self.crypt_settings
            .set_current_directory(folder.clone(), Some(&mut self.file_browser));
        self.file_browser.current_image = None;

        let items = crate::components::audio::collect_playlist_in(&folder);
        let start = items
            .iter()
            .position(|item| item.path == path)
            .unwrap_or(0);
        let decrypter = self.crypt_settings.get_decrypter().cloned();
        if let Err(err) = self
            .audio
            .play_playlist_from(items, start, decrypter.as_ref())
        {
            warn!("Failed to play audio from gallery: {err}");
        }
        self.viewer = None;
    }

    /// A music tile hands over the recursive gallery audio order.  Keep the
    /// gallery's folder as the full UI root and play that exact sequence.
    fn play_audio_from_gallery(
        &mut self,
        path: PathBuf,
        playlist: Vec<PathBuf>,
        folder: PathBuf,
        ctx: &egui::Context,
    ) {
        self.video.close(ctx);
        self.audio.stop_audio();
        self.audio.set_fullscreen(false, ctx);
        self.viewer = None;
        self.crypt_settings
            .set_current_directory(folder, Some(&mut self.file_browser));
        self.file_browser.current_image = None;
        self.file_browser.pending_video = None;
        let items: Vec<crate::components::audio::PlaylistItem> = playlist
            .into_iter()
            .map(crate::components::audio::PlaylistItem::from_path)
            .collect();
        let start = items
            .iter()
            .position(|item| item.path == path)
            .unwrap_or(0);
        let decrypter = self.crypt_settings.get_decrypter().cloned();
        if let Err(err) = self
            .audio
            .play_playlist_from(items, start, decrypter.as_ref())
        {
            warn!("Failed to play audio from gallery: {err}");
        }
    }

    /// Open a folder in the Explorer-like gallery grid.
    pub fn open_gallery(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.video.close(ctx);
        self.audio.stop_audio();
        self.audio.set_fullscreen(false, ctx);
        self.viewer = Some(ViewerSession::from_folder(folder));
    }

    /// Open a folder in the full browser UI without entering the image-only
    /// gallery.  Used for the game's `movies` directory and `--full`.
    pub fn open_directory_in_full_ui(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.video.close(ctx);
        self.audio.stop_audio();
        self.audio.set_fullscreen(false, ctx);
        self.viewer = None;
        self.file_browser.current_image = None;
        self.file_browser.pending_video = None;
        self.crypt_settings
            .set_current_directory(folder, Some(&mut self.file_browser));
    }

    /// Start a movie in the persistent right-hand pane.  Called from the file
    /// list, drag-and-drop and command-line opening.
    pub fn start_video(&mut self, path: &Path, ctx: &egui::Context) {
        let root = match &self.crypt_settings.current_folder {
            Some(folder) if path.starts_with(folder) => folder.clone(),
            _ => video::playlist_root_for(path),
        };
        let playlist = video::collect_video_playlist(&root);
        self.start_video_playlist(path, playlist, ctx);
    }

    fn start_video_playlist(&mut self, path: &Path, playlist: Vec<PathBuf>, ctx: &egui::Context) {
        self.audio.set_fullscreen(false, ctx);
        self.audio.stop_audio();
        self.file_browser.current_image = None;
        self.file_browser.pending_video = None;
        let decrypter = self.crypt_settings.get_decrypter().cloned();
        if let Err(err) = self
            .video
            .open_in_playlist(path, playlist, ctx, decrypter.as_ref())
        {
            warn!("Failed to open video {}: {err}", path.display());
        }
    }

    /// Full-UI entry for a video path (double-click, command line, open with).
    pub fn open_video_in_full_ui(&mut self, path: &Path, ctx: &egui::Context) {
        // Recognise the folder containing the clicked file in the left-hand
        // tree, while previous/next still follows the wider movie library.
        let folder = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let playlist = video::collect_video_playlist(&video::playlist_root_for(path));
        self.viewer = None;
        self.crypt_settings
            .set_current_directory(folder, Some(&mut self.file_browser));
        self.start_video_playlist(path, playlist, ctx);
    }

    /// Grid tiles hand over the exact movie order they display, so the
    /// player's previous/next controls continue through the same collection.
    fn play_video_from_gallery(
        &mut self,
        path: PathBuf,
        playlist: Vec<PathBuf>,
        folder: PathBuf,
        ctx: &egui::Context,
    ) {
        self.viewer = None;
        self.crypt_settings
            .set_current_directory(folder, Some(&mut self.file_browser));
        self.start_video_playlist(&path, playlist, ctx);
    }

    /// Stop whichever app-level player was lent to the lightweight viewer.
    fn stop_viewer_media(&mut self, ctx: &egui::Context) {
        self.audio.stop_audio();
        if self.audio.is_fullscreen() {
            self.audio.set_fullscreen(false, ctx);
        }
        if self.video.is_active() || self.video.is_fullscreen() {
            self.video.close(ctx);
        }
        self.viewer_media_path = None;
    }

    /// Reuse the existing music/video engine for a double-clicked gallery
    /// item.  Playback uses only same-type siblings in the grid; the grid
    /// session itself is never dropped or reopened here.
    fn ensure_viewer_media(
        &mut self,
        viewer: &ViewerSession,
        kind: MediaKind,
        ctx: &egui::Context,
    ) {
        let already_live = self.viewer_media_path.as_deref() == Some(viewer.path.as_path())
            && match kind {
                MediaKind::Audio => self.audio.is_audio_loaded(),
                MediaKind::Video => self.video.is_active(),
                MediaKind::Image => false,
            };
        if already_live {
            return;
        }
        self.stop_viewer_media(ctx);
        let decrypter = self.crypt_settings.get_decrypter().cloned();
        match kind {
            MediaKind::Audio => {
                let playlist: Vec<PathBuf> = viewer
                    .siblings
                    .iter()
                    .filter(|path| crate::components::audio::is_audio_path(path))
                    .cloned()
                    .collect();
                let start = playlist
                    .iter()
                    .position(|path| path == &viewer.path)
                    .unwrap_or(0);
                let items = playlist
                    .into_iter()
                    .map(crate::components::audio::PlaylistItem::from_path)
                    .collect();
                if let Err(err) =
                    self.audio
                        .play_playlist_from(items, start, decrypter.as_ref())
                {
                    warn!("Failed to play audio in independent viewer: {err}");
                }
            }
            MediaKind::Video => {
                let playlist: Vec<PathBuf> = viewer
                    .siblings
                    .iter()
                    .filter(|path| video::is_video_path(path))
                    .cloned()
                    .collect();
                if let Err(err) =
                    self.video
                        .open_in_playlist(&viewer.path, playlist, ctx, decrypter.as_ref())
                {
                    warn!("Failed to play video in independent viewer: {err}");
                }
            }
            MediaKind::Image => {}
        }
        self.viewer_media_path = Some(viewer.path.clone());
    }

    /// Follow next/previous initiated by the reused player's own controls.
    fn sync_viewer_media(&mut self, viewer: &mut ViewerSession, kind: MediaKind) {
        let current = match kind {
            MediaKind::Audio => self
                .audio
                .current_index()
                .and_then(|index| self.audio.playlist().get(index))
                .map(|item| item.path.clone()),
            MediaKind::Video => self.video.current_path().map(Path::to_path_buf),
            MediaKind::Image => None,
        };
        if let Some(path) = current {
            if path != viewer.path {
                viewer.follow_media_path(&path);
            }
            self.viewer_media_path = Some(viewer.path.clone());
        }
    }

    /// The application's only top toolbar, shared by every mode.  It is always
    /// one physical row: buttons not fitting in the available width move into
    /// a "更多…" overflow menu instead of wrapping, overlapping or truncating.
    /// Theme is the rightmost pinned button in Default/Gallery only.
    fn show_top_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        mut viewer: Option<&mut ViewerSession>,
    ) -> Option<TopToolbarAction> {
        let mut entries: Vec<ToolEntry> = Vec::new();
        let mut theme_visible = false;
        let mut compact = false;
        if let Some(v) = viewer.as_deref() {
            compact = true;
            match v.screen {
                Screen::Gallery => {
                    theme_visible = true;
                    let selected = v.selection_len();
                    let selected_images = v.selected_sources().len();
                    entries.push(
                        ToolEntry::button(ToolItem::OpenFolder, "打开文件夹…", true)
                            .tip("选择新文件夹并在网格中打开"),
                    );
                    entries.push(
                        ToolEntry::button(ToolItem::ZoomOut, "缩小", true)
                            .group()
                            .tip("-"),
                    );
                    entries.push(ToolEntry::button(ToolItem::ZoomIn, "放大", true).tip("+"));
                    entries.push(
                        ToolEntry::label(format!(
                            "{} · 共{}个 · 已选{}",
                            v.folder_name(),
                            v.siblings.len(),
                            selected
                        ))
                        .group(),
                    );
                    entries.push(
                        ToolEntry::button(ToolItem::SelectAll, "全选", true)
                            .group()
                            .tip("选中网格中的所有项目（Alt+A）"),
                    );
                    entries.push(
                        ToolEntry::button(
                            ToolItem::BatchSelected,
                            format!("批量保存所选({selected})"),
                            selected > 0,
                        )
                        .tip("把选中的图片、音频、视频解密后批量保存到所选文件夹"),
                    );
                    entries.push(
                        ToolEntry::button(ToolItem::PlaySequence, "循环播放", selected_images >= 2)
                            .tip(format!(
                                "按网格顺序循环播放选中的图片（已选{}张，至少需要2张）",
                                selected_images
                            )),
                    );
                    entries.push(
                        ToolEntry::button(ToolItem::FullInterface, "完整界面", true)
                            .group()
                            .tip("返回默认完整界面"),
                    );
                    entries.push(ToolEntry::button(ToolItem::CryptSettings, "加密设置", true));
                    entries.push(ToolEntry::button(ToolItem::UiSettings, "界面设置", true));
                }
                Screen::Single => {
                    compact = true;
                    let kind = MediaKind::of_path(&v.path).unwrap_or(MediaKind::Image);
                    let noun = kind.noun();
                    let back_label = if v.has_gallery_return() { "← 网格" } else { "网格" };
                    entries.push(ToolEntry::button(
                        ToolItem::BackToGrid,
                        back_label,
                        true,
                    ));
                    if kind == MediaKind::Image {
                        entries.push(
                            ToolEntry::button(ToolItem::FitWindow, "适应窗口", true).tip("F"),
                        );
                        entries.push(
                            ToolEntry::button(ToolItem::ActualSize, "1:1", true)
                                .tip("双击画面切换"),
                        );
                        let percent = (v.fit_scale * v.zoom * 100.0).round().max(1.0) as i32;
                        entries.push(
                            ToolEntry::label(format!(
                                "{} · {}/{} · {}%",
                                v.file_name(),
                                v.index + 1,
                                v.siblings.len(),
                                percent
                            ))
                            .group(),
                        );
                    } else {
                        entries.push(
                            ToolEntry::label(format!(
                                "{noun} · {} · {}/{}",
                                v.file_name(),
                                v.index + 1,
                                v.siblings.len()
                            ))
                            .group(),
                        );
                    }
                    entries.push(
                        ToolEntry::button(ToolItem::SaveCurrent, format!("保存{noun}"), true)
                            .group()
                            .tip(match kind {
                                MediaKind::Image => "把当前图片解密为 PNG，快速保存到 下载\\RPGMViewer导出\\图片",
                                MediaKind::Audio => "把当前音频解密为普通原格式，快速保存到 下载\\RPGMViewer导出\\音频",
                                MediaKind::Video => "把当前视频解密为普通原格式，快速保存到 下载\\RPGMViewer导出\\视频",
                            }),
                    );
                    entries.push(
                        ToolEntry::button(ToolItem::SaveAs, format!("{noun}另存为…"), true)
                            .tip(format!("选择位置，把当前{noun}解密后另存为普通文件")),
                    );
                    entries.push(
                        ToolEntry::button(
                            ToolItem::BatchSelected,
                            format!("批量保存所选({})…", v.selection_len()),
                            v.selection_len() > 0,
                        )
                        .tip("把网格中保留的选中项按各自格式批量保存"),
                    );
                    entries.push(
                        ToolEntry::button(ToolItem::FullInterface, "完整界面", true)
                            .group()
                            .tip("在完整界面打开当前素材"),
                    );
                }
                Screen::Sequence => {
                    compact = true;
                    entries.push(ToolEntry::button(ToolItem::BackToGrid, "← 网格", true));
                    if let Some(seq) = v.sequence() {
                        let total = seq.len();
                        let current = seq.current.min(total.saturating_sub(1));
                        let name = seq
                            .paths
                            .get(current)
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        entries.push(
                            ToolEntry::label(format!(
                                "图片循环播放 · {} · {}/{} 帧 · {} FPS",
                                name,
                                current + 1,
                                total,
                                seq.fps
                            ))
                            .group(),
                        );
                    }
                }
            }
        } else {
            // Default full browser / welcome screen.
            theme_visible = true;
            entries.push(
                ToolEntry::button(ToolItem::OpenFolder, "打开文件夹…", true)
                    .tip("选择要浏览的素材文件夹"),
            );
            let opened_folder = self.crypt_settings.current_folder.is_some();
            entries.push(
                ToolEntry::button(
                    ToolItem::OpenGallery,
                    if opened_folder { "网格浏览" } else { "网格浏览…" },
                    true,
                )
                .tip(if opened_folder {
                    "用已打开的文件夹进入网格浏览"
                } else {
                    "选择一个文件夹进入网格浏览"
                }),
            );
            entries.push(
                ToolEntry::button(
                    ToolItem::SaveImage,
                    "另存图片",
                    self.file_browser.current_image.is_some(),
                )
                .group()
                .tip("把当前显示的图片另存为 PNG"),
            );
            entries.push(
                ToolEntry::button(
                    ToolItem::BatchSave,
                    "批量另存",
                    self.crypt_settings.current_folder.is_some(),
                )
                .tip("把当前文件夹里的图片全部另存为 PNG"),
            );
            entries.push(
                ToolEntry::button(ToolItem::CryptSettings, "加密设置", true)
                    .group(),
            );
            entries.push(ToolEntry::button(ToolItem::UiSettings, "界面设置", true));
        }

        // Theme button text only, describing the currently active theme.
        let theme_text = if self.light_theme { "浅色主题" } else { "深色主题" };
        let theme_tip = if self.light_theme {
            "当前：浅色主题。点击切换为深色紫色主题"
        } else {
            "当前：深色紫色主题。点击切换为浅色主题"
        };
        let mut clicked: Option<ToolItem> = None;
        Panel::top("top_panel").show(ui, |ui| {
            ui.horizontal(|ui| {
                if compact {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().button_padding.x = 8.0;
                }
                let gap = ui.spacing().item_spacing.x;
                let pad_x = ui.spacing().button_padding.x;
                let sep_extra = gap + 13.0;
                let available = ui.available_width();
                let button_w = |text: &str| toolbar_button_width(ui, text, pad_x);
                let entry_w = |entry: &ToolEntry| -> f32 {
                    if entry.item.is_some() {
                        button_w(&entry.text)
                    } else {
                        toolbar_label_width(ui, &entry.text)
                    }
                };
                let theme_cost = if theme_visible {
                    gap + button_w(theme_text)
                } else {
                    0.0
                };
                let budget = (available - theme_cost).max(0.0);
                let prefix_cost = |count: usize| -> f32 {
                    let mut used = 0.0;
                    for (index, entry) in entries.iter().take(count).enumerate() {
                        if index > 0 {
                            used += gap;
                            if entry.group_start {
                                used += sep_extra;
                            }
                        }
                        used += entry_w(entry);
                    }
                    used
                };
                let mut visible = 0usize;
                for count in 1..=entries.len() {
                    if prefix_cost(count) <= budget {
                        visible = count;
                    } else {
                        break;
                    }
                }
                let overflow_text = "更多…";
                let overflow_w = button_w(overflow_text);
                let remaining = entries.len().saturating_sub(visible);
                if remaining > 0 {
                    // Reserve room for the overflow button itself; move the
                    // lowest-priority trailing entries into its menu.
                    while visible > 0
                        && prefix_cost(visible) + if visible > 0 { gap } else { 0.0 } + overflow_w
                            > budget
                    {
                        visible -= 1;
                    }
                }
                for index in 0..visible {
                    let entry = &entries[index];
                    if index > 0 && entry.group_start {
                        ui.separator();
                    }
                    if let Some(item) = entry.item {
                        let response =
                            ui.add_enabled(entry.enabled, egui::Button::new(entry.text.as_str()));
                        let response = match &entry.tip {
                            Some(tip) => response.on_hover_text(tip),
                            None => response,
                        };
                        if response.clicked() {
                            clicked = Some(item);
                        }
                    } else {
                        ui.label(egui::RichText::new(entry.text.as_str()).monospace());
                    }
                }
                if remaining > 0 {
                    ui.menu_button(overflow_text, |ui| {
                        ui.set_min_width(190.0);
                        for entry in &entries[visible..] {
                            if let Some(item) = entry.item {
                                let response = ui.add_enabled(
                                    entry.enabled,
                                    egui::Button::new(entry.text.as_str()),
                                );
                                let response = match &entry.tip {
                                    Some(tip) => response.on_hover_text(tip),
                                    None => response,
                                };
                                if response.clicked() {
                                    clicked = Some(item);
                                    ui.close();
                                }
                            } else {
                                ui.label(egui::RichText::new(entry.text.as_str()).monospace());
                            }
                        }
                    });
                }
                if theme_visible {
                    if visible > 0 || remaining > 0 {
                        ui.separator();
                    }
                    if ui
                        .button(theme_text)
                        .on_hover_text(theme_tip)
                        .clicked()
                    {
                        clicked = Some(ToolItem::Theme);
                    }
                }
            });
        });

        let item = clicked?;
        match item {
            ToolItem::OpenFolder => return Some(TopToolbarAction::OpenFolder),
            ToolItem::OpenGallery => return Some(TopToolbarAction::OpenGallery),
            ToolItem::Theme => {
                self.light_theme = !self.light_theme;
                theme::apply(ctx, self.light_theme);
            }
            ToolItem::SaveImage => {
                if let Some((source, _)) = self.file_browser.current_image.clone() {
                    self.save_image_dialog(source);
                }
            }
            ToolItem::BatchSave => {
                if let Some(folder) = self.crypt_settings.current_folder.clone() {
                    let sources = asset_io::collect_images_in(&folder);
                    self.save_batch_dialog(sources);
                }
            }
            ToolItem::CryptSettings => self.crypt_settings.toggle_settings(),
            ToolItem::UiSettings => self.ui_settings.toggle_ui_settings(),
            ToolItem::ZoomOut
            | ToolItem::ZoomIn
            | ToolItem::SelectAll
            | ToolItem::BatchSelected
            | ToolItem::PlaySequence
            | ToolItem::FullInterface
            | ToolItem::BackToGrid
            | ToolItem::FitWindow
            | ToolItem::ActualSize
            | ToolItem::SaveCurrent
            | ToolItem::SaveAs => {
                if let Some(viewer) = viewer.as_deref_mut() {
                    match item {
                        ToolItem::ZoomOut => {
                            viewer.tile_size = (viewer.tile_size / 1.2).max(72.0);
                        }
                        ToolItem::ZoomIn => {
                            viewer.tile_size = (viewer.tile_size * 1.2).min(320.0);
                        }
                        ToolItem::SelectAll => viewer.select_all(),
                        ToolItem::BatchSelected => {
                            let sources = viewer.selected_media();
                            if !sources.is_empty() {
                                viewer.action = Some(ViewerAction::SaveBatch(sources));
                            }
                        }
                        ToolItem::PlaySequence => {
                            viewer.start_sequence(ctx);
                        }
                        ToolItem::FullInterface => {
                            let path = if viewer.screen == Screen::Gallery {
                                viewer.folder.clone()
                            } else {
                                viewer.path.clone()
                            };
                            viewer.action = Some(ViewerAction::OpenFull(path));
                        }
                        ToolItem::BackToGrid => {
                            if viewer.external_media_kind().is_some() {
                                self.stop_viewer_media(ctx);
                            }
                            viewer.back_to_gallery();
                            ctx.request_repaint();
                        }
                        ToolItem::FitWindow => {
                            viewer.zoom = 1.0;
                            viewer.pan = egui::Vec2::ZERO;
                        }
                        ToolItem::ActualSize => {
                            viewer.zoom = if viewer.fit_scale > 0.0 {
                                1.0 / viewer.fit_scale
                            } else {
                                1.0
                            };
                            viewer.pan = egui::Vec2::ZERO;
                        }
                        ToolItem::SaveCurrent => {
                            viewer.action = Some(ViewerAction::SaveCurrent(viewer.path.clone()));
                        }
                        ToolItem::SaveAs => {
                            viewer.action = Some(ViewerAction::SaveImageAs(viewer.path.clone()));
                        }
                        _ => {}
                    }
                }
            }
        }
        None
    }

    /// Drop everything restored from the previous session: opened folder,
    /// per-folder crypt settings (including keys), search and shown image.
    fn clear_session(&mut self) {
        self.crypt_settings = CryptManager::default();
        self.file_browser = FileBrowser::default();
        self.dropped_file = DroppedFile::default();
        self.image_viewer = ImageViewer::default();
        self.video = VideoState::default();
        self.viewer = None;
        self.viewer_media_path = None;
    }

    fn single_export_report(source: &Path, dest: PathBuf) -> asset_io::ExportReport {
        match asset_io::export_media(source, &dest) {
            Ok(()) => asset_io::ExportReport {
                saved: 1,
                failed: 0,
                dest,
                errors: Vec::new(),
            },
            Err(err) => asset_io::ExportReport {
                saved: 0,
                failed: 1,
                dest,
                errors: vec![format!("{}：{err}", source.display())],
            },
        }
    }

    /// "Save as" for one medium: pictures become PNG, audio/video are
    /// decrypted into their original plain container chosen by the dialog.
    fn save_image_dialog(&mut self, source: PathBuf) {
        let Some(kind) = MediaKind::of_path(&source) else {
            self.export_report = Some(asset_io::ExportReport {
                saved: 0,
                failed: 1,
                dest: source.clone(),
                errors: vec![format!("{}：不支持的媒体类型", source.display())],
            });
            return;
        };
        let ext = asset_io::export_extension(&source);
        let filter_name = match kind {
            MediaKind::Image => "PNG 图片",
            MediaKind::Audio => "解密后的音频",
            MediaKind::Video => "解密后的视频",
        };
        let Some(dest) = rfd::FileDialog::new()
            .set_title(format!("另存{}为…", kind.noun()))
            .set_file_name(asset_io::export_file_name(&source))
            .add_filter(filter_name, &[ext.as_str()])
            .save_file()
        else {
            return;
        };
        let same_ext = dest
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case(&ext));
        let dest = if same_ext {
            dest
        } else {
            dest.with_extension(&ext)
        };
        self.export_report = Some(Self::single_export_report(&source, dest));
    }

    /// Quick single-item save: no dialog. Writes a decrypted plain file under
    /// the user's Downloads\RPGMViewer导出\<type> folder, never overwriting.
    fn quick_save_media(&mut self, source: PathBuf) {
        let Some(kind) = MediaKind::of_path(&source) else {
            self.export_report = Some(asset_io::ExportReport {
                saved: 0,
                failed: 1,
                dest: source.clone(),
                errors: vec![format!("{}：不支持的媒体类型", source.display())],
            });
            return;
        };
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let downloads = home.join("Downloads");
        let base = if downloads.is_dir() { downloads } else { home };
        let dir = base.join("RPGMViewer导出").join(kind.export_folder());
        let report = if let Err(err) = std::fs::create_dir_all(&dir) {
            asset_io::ExportReport {
                saved: 0,
                failed: 1,
                dest: dir,
                errors: vec![format!("无法创建导出目录：{err}")],
            }
        } else {
            let dest = asset_io::unique_path(dir.join(asset_io::export_file_name(&source)));
            Self::single_export_report(&source, dest)
        };
        self.export_report = Some(report);
    }

    /// Batch save selected pictures/audio/video into a chosen folder.
    fn save_batch_dialog(&mut self, sources: Vec<PathBuf>) {
        if sources.is_empty() {
            return;
        }
        let Some(dest_dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let report = asset_io::export_media_batch(&sources, &dest_dir, |_, _| {});
            let _ = tx.send(report);
        });
        self.export_rx = Some(rx);
    }

    fn poll_export(&mut self) {
        let Some(rx) = self.export_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(report) => {
                self.export_report = Some(report);
                self.export_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.export_rx = None;
            }
        }
    }

    fn show_export_report(&mut self, ctx: &egui::Context) {
        let Some(report) = self.export_report.take() else {
            return;
        };
        let mut close = false;

        egui::Window::new("保存结果")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("成功 {} 个，失败 {} 个", report.saved, report.failed));
                ui.label(format!("输出位置：{}", report.dest.display()));
                if !report.errors.is_empty() {
                    ui.separator();
                    for error in &report.errors {
                        ui.colored_label(egui::Color32::from_rgb(255, 140, 140), error);
                    }
                }
                ui.add_space(4.0);
                if ui.button("好").clicked() {
                    close = true;
                }
            });

        if !close {
            self.export_report = Some(report);
        }
    }

    /// Leave viewer mode and show the regular browser UI for the file's folder.
    pub fn open_in_full_ui(&mut self, path: &Path, ctx: &egui::Context) {
        self.video.close(ctx);
        let folder = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."))
        };
        self.crypt_settings
            .set_current_directory(folder, Some(&mut self.file_browser));

        if path.is_file() {
            let decrypter = self.crypt_settings.get_decrypter().cloned();
            match ImageViewer::load_image(path, ctx, decrypter) {
                Some(texture) => {
                    self.file_browser.current_image = Some((path.to_path_buf(), texture));
                }
                None => warn!("Failed to load {} in the full UI", path.display()),
            }
        }
        self.viewer = None;
    }
}

impl eframe::App for ImageViewerApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.ui_settings.keep_history {
            eframe::set_value(storage, eframe::APP_KEY, self);
        } else {
            // Never write the last opened folder (or its key) to disk.
            let clean = Self {
                ui_settings: self.ui_settings.clone(),
                light_theme: self.light_theme,
                ..Self::default()
            };
            eframe::set_value(storage, eframe::APP_KEY, &clean);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.poll_export();
        self.show_export_report(&ctx);

        // Single-file "image viewer" mode: draw nothing but the picture.
        if let Some(mut viewer) = self.viewer.take() {
            // Every lightweight screen shares the single application toolbar.
            // Its buttons/labels are chosen dynamically from ViewerSession's
            // current screen; independent viewers omit the theme switch.
            self.ui_settings.apply(&ctx);
            match self.show_top_toolbar(ui, &ctx, Some(&mut viewer)) {
                Some(TopToolbarAction::OpenFolder) => {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.open_gallery(path, &ctx);
                        return;
                    }
                }
                Some(TopToolbarAction::OpenGallery) => {
                    let folder = viewer.folder.clone();
                    self.open_gallery(folder, &ctx);
                    return;
                }
                None => {}
            }
            if viewer.screen == Screen::Gallery {
                if self.ui_settings.show_ui_settings {
                    use crate::components::ui_settings::ui::UiSettingsWindow;
                    UiSettingsWindow::show(&ctx, &mut self.ui_settings, &mut self.file_browser);
                }
                if self.crypt_settings.show_settings() {
                    CryptSettingsWindow::show(&ctx, &mut self.crypt_settings);
                }
            }
            let external_kind = viewer.external_media_kind();
            let returned_to_grid = if let Some(kind) = external_kind {
                if viewer.return_requested(&ctx) {
                    // Right click / Esc: stop the engine but keep every bit of
                    // gallery state alive for the next frame.
                    self.stop_viewer_media(&ctx);
                    true
                } else {
                    self.ensure_viewer_media(&viewer, kind, &ctx);
                    viewer.update_window_title(&ctx);
                    let decrypter = self.crypt_settings.get_decrypter().cloned();
                    match kind {
                        MediaKind::Audio => {
                            self.audio.tick(decrypter.as_ref());
                            self.audio.handle_shortcuts(&ctx, decrypter.as_ref());
                            self.audio.show_full(ui, &ctx, decrypter.as_ref());
                        }
                        MediaKind::Video => {
                            self.video.handle_shortcuts(&ctx, decrypter.as_ref());
                            self.video.show(ui, &ctx, decrypter.as_ref());
                        }
                        MediaKind::Image => {}
                    }
                    // The reused player's own next/previous controls advance
                    // the same live gallery session. A click on our overlay
                    // takes effect next frame when ensure() sees the new path.
                    self.sync_viewer_media(&mut viewer, kind);
                    false
                }
            } else {
                viewer.show(ui, &ctx);
                false
            };
            if returned_to_grid {
                // Do not draw the gallery in the same frame as the right-click
                // that returned here, otherwise that click could open a tile menu.
                self.viewer = Some(viewer);
                return;
            }
            match viewer.action.take() {
                Some(ViewerAction::OpenFull(path)) => {
                    self.stop_viewer_media(&ctx);
                    self.open_in_full_ui(&path, &ctx);
                }
                Some(ViewerAction::PlayAudio(path)) => {
                    self.stop_viewer_media(&ctx);
                    self.play_audio_in_full_ui(&path, &ctx);
                }
                Some(ViewerAction::PlayAudioList {
                    path,
                    playlist,
                    folder,
                }) => {
                    self.stop_viewer_media(&ctx);
                    self.play_audio_from_gallery(path, playlist, folder, &ctx);
                }
                Some(ViewerAction::PlayVideo {
                    path,
                    playlist,
                    folder,
                }) => {
                    self.stop_viewer_media(&ctx);
                    self.play_video_from_gallery(path, playlist, folder, &ctx)
                }
                Some(ViewerAction::SaveCurrent(path)) => {
                    self.quick_save_media(path);
                    self.viewer = Some(viewer);
                }
                Some(ViewerAction::SaveImageAs(path)) => {
                    self.save_image_dialog(path);
                    self.viewer = Some(viewer);
                }
                Some(ViewerAction::SaveBatch(sources)) => {
                    self.save_batch_dialog(sources);
                    self.viewer = Some(viewer);
                }
                Some(ViewerAction::Close) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                None => self.viewer = Some(viewer),
            }
            return;
        }

        self.ui_settings.apply(&ctx);

        // Keep the tiny player moving: switch to the next track when one ends.
        let decrypter = self.crypt_settings.get_decrypter().cloned();
        self.audio.tick(decrypter.as_ref());

        // Video shortcuts are handled only while a movie pane is active.
        // `was_video` preserves the pre-shortcut state so Esc is not also
        // interpreted as the full-UI "clear picture" shortcut.
        let was_video = self.video.is_active();
        self.video.handle_shortcuts(&ctx, decrypter.as_ref());
        if self.audio.is_audio_loaded()
            && !self.video.is_active()
            && self.file_browser.current_image.is_none()
        {
            self.audio.handle_shortcuts(&ctx, decrypter.as_ref());
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !was_video {
            self.file_browser.current_image = None;
            debug!("Esc pressed, current_image reset to None");
        }

        // Immersive playback: only the video and its compact transport bar.
        if self.video.is_active() && self.video.is_fullscreen() {
            self.video.show(ui, &ctx, decrypter.as_ref());
            return;
        }
        // The music pane can use the same immersive full-window layout; its
        // dark artwork card and footer are identical to the right-hand view.
        if self.audio.is_audio_loaded()
            && !self.video.is_active()
            && self.file_browser.current_image.is_none()
            && self.audio.is_fullscreen()
        {
            self.audio.show_full(ui, &ctx, decrypter.as_ref());
            return;
        }

        match self.show_top_toolbar(ui, &ctx, None) {
            Some(TopToolbarAction::OpenFolder) => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.audio.stop_audio();
                    self.audio.set_fullscreen(false, &ctx);
                    self.video.close(&ctx);
                    self.file_browser.current_image = None;
                    self.crypt_settings
                        .set_current_directory(path, Some(&mut self.file_browser));
                }
            }
            Some(TopToolbarAction::OpenGallery) => {
                let opened_folder = self.crypt_settings.current_folder.clone();
                match opened_folder {
                    Some(folder) => self.open_gallery(folder, &ctx),
                    None => {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.open_gallery(folder, &ctx);
                        }
                    }
                }
            }
            None => {}
        }

        if self.ui_settings.show_ui_settings {
            use crate::components::ui_settings::ui::UiSettingsWindow;
            UiSettingsWindow::show(&ctx, &mut self.ui_settings, &mut self.file_browser);
        }

        if self.crypt_settings.show_settings() {
            CryptSettingsWindow::show(&ctx, &mut self.crypt_settings);
        }

        Panel::left("files_panel")
            .resizable(true)
            .default_size(200.0)
            .min_size(10.0)
            .show(ui, |ui| {
                self.file_browser.show(
                    ui,
                    &ctx,
                    &mut self.crypt_settings,
                    &self.ui_settings,
                    &mut self.audio,
                );
            });

        // A click on a movie row is a request handled by the application; the
        // left-hand list keeps its original rendering and layout untouched.
        if let Some(path) = self.file_browser.pending_video.take() {
            self.start_video(&path, &ctx);
        } else if self.video.is_active()
            && (self.file_browser.current_image.is_some() || self.audio.is_audio_loaded())
        {
            // Clicking a picture/audio row switches away from the movie pane.
            self.video.close(&ctx);
        }

        // Audio takes over the main area while a track is open; opening a picture
        // or movie switches back to its own right-hand view.
        let show_audio_view =
            self.audio.is_audio_loaded() && self.file_browser.current_image.is_none();

        if !show_audio_view && self.audio.is_audio_loaded() {
            Panel::bottom("audio_player").min_size(60.0).show(ui, |ui| {
                self.audio.show(ui, decrypter.as_ref());
            });
        }

        if show_audio_view {
            self.audio.show_full(ui, &ctx, decrypter.as_ref());
        } else if self.video.is_active() {
            self.video.show(ui, &ctx, decrypter.as_ref());
        } else {
            self.image_viewer
                .show(ui, &mut self.crypt_settings, &mut self.file_browser);
        }

        if self.ui_settings.show_logger {
            egui::Window::new("日志")
                .open(&mut self.ui_settings.show_logger)
                .show(&ctx, |ui| {
                    logger::logger_ui().show(ui);
                });
        }
        self.dropped_file
            .show(&ctx, &mut self.crypt_settings, &mut self.file_browser);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal in-memory `eframe::Storage` so the save/load logic can be
    /// tested without touching the real user profile.
    #[derive(Default)]
    struct MemStorage(std::collections::HashMap<String, String>);

    impl eframe::Storage for MemStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }

        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }

        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }

        fn flush(&mut self) {}
    }

    fn app_with_open_folder() -> ImageViewerApp {
        let mut app = ImageViewerApp::default();
        app.crypt_settings
            .set_current_directory(PathBuf::from(r"C:\SomeGame\www\img"), None);
        assert!(app.crypt_settings.current_folder.is_some());
        app
    }

    #[test]
    fn clear_session_forgets_the_opened_folder() {
        let mut app = app_with_open_folder();
        app.clear_session();
        assert!(app.crypt_settings.current_folder.is_none());
        assert!(app.crypt_settings.get_settings().is_none());
        assert!(app.file_browser.current_image.is_none());
    }

    #[test]
    fn save_without_history_writes_no_folder_path() {
        let mut app = app_with_open_folder();
        app.ui_settings.keep_history = false;

        let mut storage = MemStorage::default();
        <ImageViewerApp as eframe::App>::save(&mut app, &mut storage);

        let dumped = format!("{:?}", storage.0);
        assert!(
            !dumped.contains("SomeGame"),
            "state must not remember the folder: {dumped}"
        );
        // UI preferences are still persisted.
        assert!(dumped.contains("keep_history"));
        assert!(dumped.contains("ui_scale"));
    }

    #[test]
    fn save_with_history_keeps_the_folder_path() {
        let mut app = app_with_open_folder();
        app.ui_settings.keep_history = true;

        let mut storage = MemStorage::default();
        <ImageViewerApp as eframe::App>::save(&mut app, &mut storage);

        let dumped = format!("{:?}", storage.0);
        assert!(
            dumped.contains("SomeGame"),
            "history mode should keep the folder: {dumped}"
        );
    }
}
