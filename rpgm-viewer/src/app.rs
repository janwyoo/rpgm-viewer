use std::path::{Path, PathBuf};

use log::{debug, trace, warn};

use crate::components::asset_io;
use crate::components::audio::AudioState;
use crate::components::crypt_manager::CryptManager;
use crate::components::crypt_settings::ui::CryptSettingsWindow;
use crate::components::dropped_file::DroppedFile;
use crate::components::file_browser::FileBrowser;
use crate::components::image_viewer::ImageViewer;
use crate::components::logger;
use crate::components::ui_settings::UiSettings;
use crate::components::viewer::{ViewerAction, ViewerSession};
use crate::theme;
use egui::Panel;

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
}

impl ImageViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);

        if let Some(storage) = cc.storage {
            let mut app: Self = eframe::get_value(storage, eframe::APP_KEY).unwrap_or_default();
            app.audio = AudioState::new();
            if !app.ui_settings.keep_history {
                app.clear_session();
            }
            return app;
        }

        let mut app = Self::default();
        app.audio = AudioState::new();
        app
    }

    /// Open a single file in the lightweight "image viewer" mode.
    ///
    /// This is what runs when the executable is started with a file argument
    /// (e.g. double-clicking an encrypted asset in Explorer). Audio files skip
    /// the viewer and start playing in the full UI instead.
    pub fn open_viewer(&mut self, path: PathBuf) {
        if crate::components::audio::is_audio_path(&path) {
            self.play_audio_in_full_ui(&path);
            return;
        }
        self.viewer = Some(ViewerSession::from_file(path));
    }

    /// Open the full UI rooted at `path`'s folder and start playing it.
    fn play_audio_in_full_ui(&mut self, path: &Path) {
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

    /// Open a folder in the Explorer-like gallery grid.
    pub fn open_gallery(&mut self, folder: PathBuf) {
        self.viewer = Some(ViewerSession::from_folder(folder));
    }

    /// Drop everything restored from the previous session: opened folder,
    /// per-folder crypt settings (including keys), search and shown image.
    fn clear_session(&mut self) {
        self.crypt_settings = CryptManager::default();
        self.file_browser = FileBrowser::default();
        self.dropped_file = DroppedFile::default();
        self.image_viewer = ImageViewer::default();
        self.viewer = None;
    }

    /// "Save as" for one picture: decrypt it and write a PNG.
    fn save_image_dialog(&mut self, source: PathBuf) {
        let stem = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "image".to_string());
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name(format!("{stem}.png"))
            .add_filter("PNG 图片", &["png"])
            .save_file()
        else {
            return;
        };
        let dest = if dest.extension().is_none() {
            dest.with_extension("png")
        } else {
            dest
        };

        let report = match asset_io::export_image(&source, &dest) {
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
        };
        self.export_report = Some(report);
    }

    /// "Save all as PNG" for a list of pictures (runs on a worker thread).
    fn save_batch_dialog(&mut self, sources: Vec<PathBuf>) {
        if sources.is_empty() {
            return;
        }
        let Some(dest_dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let report = asset_io::export_batch(&sources, &dest_dir, |_, _| {});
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

        egui::Window::new("另存结果")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("成功 {} 张，失败 {} 张", report.saved, report.failed));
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
    fn open_in_full_ui(&mut self, path: &Path, ctx: &egui::Context) {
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
            viewer.show(ui, &ctx);
            match viewer.action.take() {
                Some(ViewerAction::OpenFull(path)) => self.open_in_full_ui(&path, &ctx),
                Some(ViewerAction::PlayAudio(path)) => self.play_audio_in_full_ui(&path),
                Some(ViewerAction::SaveImage(path)) => {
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

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.file_browser.current_image = None;
            debug!("Esc pressed, current_image reset to None");
        }

        Panel::top("top_panel").show(ui, |ui| {
            ui.horizontal(|ui| {
                // Flat toolbar: every action is one click away, no drop-down.
                if ui.button("打开文件夹…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.audio.stop_audio();
                        self.file_browser.current_image = None;
                        self.crypt_settings
                            .set_current_directory(path, Some(&mut self.file_browser));
                    }
                }

                // Re-use the folder already opened here; only ask when we have none.
                let opened_folder = self.crypt_settings.current_folder.clone();
                let gallery_label = if opened_folder.is_some() {
                    "网格浏览"
                } else {
                    "网格浏览…"
                };
                if ui
                    .button(gallery_label)
                    .on_hover_text(if opened_folder.is_some() {
                        "用已打开的文件夹进入网格浏览"
                    } else {
                        "选择一个文件夹进入网格浏览"
                    })
                    .clicked()
                {
                    match opened_folder {
                        Some(folder) => self.open_gallery(folder),
                        None => {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                self.open_gallery(folder);
                            }
                        }
                    }
                }

                ui.separator();

                let current = self
                    .file_browser
                    .current_image
                    .as_ref()
                    .map(|(path, _)| path.clone());
                if ui
                    .add_enabled(current.is_some(), egui::Button::new("另存图片"))
                    .on_hover_text("把当前显示的图片另存为 PNG")
                    .clicked()
                {
                    if let Some(source) = current {
                        self.save_image_dialog(source);
                    }
                }

                let batch_folder = self.crypt_settings.current_folder.clone();
                if ui
                    .add_enabled(batch_folder.is_some(), egui::Button::new("批量另存"))
                    .on_hover_text("把当前文件夹里的图片全部另存为 PNG")
                    .clicked()
                {
                    if let Some(folder) = batch_folder {
                        let sources = asset_io::collect_images_in(&folder);
                        self.save_batch_dialog(sources);
                    }
                }

                ui.separator();
                if ui.button("加密设置").clicked() {
                    self.crypt_settings.toggle_settings();
                }
                if ui.button("界面设置").clicked() {
                    self.ui_settings.toggle_ui_settings();
                }
                if !cfg!(target_arch = "wasm32") {
                    ui.separator();
                    if ui.button("退出").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            });
        });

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

        // Audio takes over the main area while a track is open; opening a picture
        // switches back to the image view (with a slim transport bar kept below).
        let show_audio_view =
            self.audio.is_audio_loaded() && self.file_browser.current_image.is_none();

        if !show_audio_view && self.audio.is_audio_loaded() {
            Panel::bottom("audio_player").min_size(60.0).show(ui, |ui| {
                self.audio.show(ui, decrypter.as_ref());
            });
        }

        if show_audio_view {
            self.audio.show_full(ui, decrypter.as_ref());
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
