use super::UiSettings;
use crate::components::file_browser::FileBrowser;

pub struct UiSettingsWindow;

impl UiSettingsWindow {
    pub fn show(ctx: &egui::Context, settings: &mut UiSettings, file_browser: &mut FileBrowser) {
        egui::Window::new("界面设置")
            .open(&mut settings.show_ui_settings)
            .show(ctx, |ui| {
                ui.checkbox(&mut settings.keep_history, "启动时恢复上次打开的文件夹")
                    .on_hover_text(
                        "默认关闭：每次启动都是空白状态，也不会把上次的目录写进配置文件。",
                    );
                ui.separator();
                ui.checkbox(&mut settings.show_thumbnails, "显示缩略图");
                if settings.show_thumbnails {
                    ui.add(
                        egui::Slider::new(&mut settings.thumbnail_size, 16.0..=256.0)
                            .text("缩略图尺寸"),
                    );

                    ui.collapsing("缩略图缓存设置", |ui| {
                        ui.add(
                            egui::Slider::new(&mut settings.thumbnail_compression_size, 32..=1024)
                                .text("缩略图分辨率"),
                        );

                        ui.add(
                            egui::Slider::new(&mut settings.cache_update, 10..=300)
                                .text("缓存刷新间隔（秒）"),
                        );

                        if ui.button("清空缩略图缓存").clicked() {
                            file_browser.clear_thumbnail_cache();
                        }
                    });
                }

                ui.add(egui::Slider::new(&mut settings.ui_scale, 1.0..=3.0).text("界面缩放"));

                ui.add(egui::Slider::new(&mut settings.font_size, 8.0..=32.0).text("字号"));

                ui.checkbox(&mut settings.show_logger, "显示日志窗口");
            });
    }
}
