pub mod ui;

use std::path::PathBuf;

use log::{debug, error, trace};
use rpgm_enc::Decrypter;

#[derive(serde::Deserialize, serde::Serialize, Default)]
pub struct ImageViewer {}

impl ImageViewer {
    pub fn load_image(
        path: &std::path::Path,
        ctx: &egui::Context,
        decrypter: Option<Decrypter>,
    ) -> Option<egui::TextureHandle> {
        let file_data = std::fs::read(path).ok()?;
        let image_data = match crate::components::asset_io::decode_media_bytes(
            path,
            file_data,
            decrypter.as_ref(),
        ) {
            Ok(bytes) => bytes,
            Err(err) => {
                error!("Unable to prepare image {:?}: {}", path, err);
                return None;
            }
        };

        match image::load_from_memory(&image_data) {
            Ok(img) => {
                debug!(
                    "Successfully loaded image: {}x{}",
                    img.width(),
                    img.height()
                );
                let size = [img.width() as _, img.height() as _];
                let image_buffer = img.to_rgba8();
                let pixels = image_buffer.as_flat_samples();
                trace!("Loading texture");
                Some(
                    ctx.load_texture(
                        path.file_name().unwrap().to_string_lossy(),
                        egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice()),
                        egui::TextureOptions::default(),
                    )
                    .clone(),
                )
            }
            Err(e) => {
                error!("Failed to load image: {}", e);
                None
            }
        }
    }
}

