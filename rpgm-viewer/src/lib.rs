#![warn(clippy::all, rust_2018_idioms)]

mod app;
mod components;
mod theme;
pub use app::ImageViewerApp;
pub use components::audio::is_audio_path;
pub use components::video::is_video_path;

