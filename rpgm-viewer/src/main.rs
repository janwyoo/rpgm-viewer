#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

use std::path::PathBuf;

/// The file or folder passed on the command line.
///
/// Explorer passes the double-clicked file as the first argument; a folder
/// argument opens the tile gallery instead.
fn target_from_args() -> Option<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|arg| {
            !arg.to_string_lossy().starts_with('-') && (arg.is_file() || arg.is_dir())
        })
}

fn wants_full_ui() -> bool {
    std::env::args()
        .skip(1)
        .any(|arg| arg == "--full" || arg == "-f")
}

// When compiling natively:
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    // env_logger::builder()
    //     .filter_level(log::LevelFilter::Trace)
    //     .init();
    egui_logger::builder()
        .init()
        .expect("Error initializing logger");

    let target = target_from_args();
    let full_ui = wants_full_ui();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            // Comfortable default: the browser, the player card and the toolbar
            // all fit without opening a near-fullscreen window.
            .with_inner_size([1024.0, 700.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(
                // NOTE: Adding an icon is optional
                eframe::icon_data::from_png_bytes(&include_bytes!("../assets/icon-256.png")[..])
                    .expect("Failed to load icon"),
            ),
        // Always open at the size above instead of restoring the previous
        // (possibly maximised) window geometry.
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "RPGM Viewer",
        native_options,
        Box::new(move |cc| {
            let mut app = rpgm_viewer::ImageViewerApp::new(cc);
            match target {
                Some(ref path) if path.is_dir() => {
                    let has_top_level_video = std::fs::read_dir(path)
                        .map(|entries| {
                            entries.filter_map(Result::ok).any(|entry| {
                                entry.path().is_file()
                                    && rpgm_viewer::is_video_path(&entry.path())
                            })
                        })
                        .unwrap_or(false);
                    let is_movies = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case("movies"));
                    if full_ui || has_top_level_video || is_movies {
                        // The game's movies directory always opens with the
                        // left-hand file list and the right-hand video pane.
                        app.open_directory_in_full_ui(path.clone(), &cc.egui_ctx);
                    } else {
                        app.open_gallery(path.clone(), &cc.egui_ctx);
                    }
                }
                Some(ref path) if rpgm_viewer::is_video_path(path) => {
                    // A .webm passed by Explorer always gets the full UI.
                    app.open_video_in_full_ui(path, &cc.egui_ctx);
                }
                Some(ref path) if full_ui => {
                    if rpgm_viewer::is_audio_path(path) {
                        app.open_viewer(path.clone(), &cc.egui_ctx);
                    } else {
                        app.open_in_full_ui(path, &cc.egui_ctx);
                    }
                }
                Some(ref path) => app.open_viewer(path.clone(), &cc.egui_ctx),
                None => {}
            }
            Ok(Box::new(app))
        }),
    )
}

// When compiling to web using trunk:
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    // Redirect `log` message to `console.log` and friends:
    eframe::WebLogger::init(log::LevelFilter::Debug).ok();

    let web_options = eframe::WebOptions::default();

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("No window")
            .document()
            .expect("No document");

        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("Failed to find the_canvas_id")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("the_canvas_id was not a HtmlCanvasElement");

        let start_result = eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|cc| Ok(Box::new(rpgm_viewer::ImageViewerApp::new(cc)))),
            )
            .await;

        // Remove the loading text and spinner:
        if let Some(loading_text) = document.get_element_by_id("loading_text") {
            match start_result {
                Ok(_) => {
                    loading_text.remove();
                }
                Err(e) => {
                    loading_text.set_inner_html(
                        "<p> The app has crashed. See the developer console for details. </p>",
                    );
                    panic!("Failed to start eframe: {e:?}");
                }
            }
        }
    });
}

