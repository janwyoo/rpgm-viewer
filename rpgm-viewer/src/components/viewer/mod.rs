//! Standalone single-file viewer ("image viewer" mode).
//!
//! This mode is used when the executable is launched with a file path
//! (for example by double-clicking an encrypted RPG Maker asset in Explorer).
//! Instead of showing the full browser UI, it renders just the picture, with
//! keyboard/scroll navigation over the other viewable files in the same folder.

pub mod ui;

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use log::{debug, warn};
use rpgm_enc::{Decrypter, FileExtension, FileType};

/// Extensions the viewer can render as a picture (encrypted first).
const IMAGE_EXTS: &[&str] = &[
    "png_", "rpgmvp", "png", "jpg", "jpeg", "gif", "bmp", "webp", "tga", "tif", "tiff",
];

/// Extensions that are audio; the viewer only tells the user about them.
const AUDIO_EXTS: &[&str] = &[
    "ogg_", "rpgmvo", "m4a_", "rpgmvm", "ogg", "m4a", "mp3", "wav", "flac",
];

#[derive(Debug, Clone)]
pub enum ViewerAction {
    /// Leave viewer mode and show the normal browser UI rooted at this folder.
    OpenFull(PathBuf),
    /// Close the window.
    Close,
}

pub struct LoadedImage {
    pub texture: egui::TextureHandle,
}

pub enum ViewerContent {
    Image(LoadedImage),
    Audio,
    Failed(String),
}

pub struct ViewerSession {
    pub path: PathBuf,
    pub siblings: Vec<PathBuf>,
    pub index: usize,
    pub content: Option<ViewerContent>,
    /// Zoom multiplier relative to "fit to window" (1.0 == fitted).
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub action: Option<ViewerAction>,
    /// Scale that maps texture pixels to screen pixels in the current frame.
    pub fit_scale: f32,
    title: Option<String>,
    dirty: bool,
}

impl ViewerSession {
    pub fn new(path: PathBuf) -> Self {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        let mut session = Self {
            path,
            siblings: Vec::new(),
            index: 0,
            content: None,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            action: None,
            fit_scale: 1.0,
            title: None,
            dirty: true,
        };
        session.refresh_siblings();
        session
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    fn refresh_siblings(&mut self) {
        let files = Self::collect_siblings(&self.path);
        self.index = files
            .iter()
            .position(|candidate| candidate == &self.path)
            .unwrap_or(0);
        self.siblings = files;
    }

    /// All viewable files in the same directory, in a natural (numeric-aware) order.
    fn collect_siblings(path: &Path) -> Vec<PathBuf> {
        let fallback = vec![path.to_path_buf()];
        let Some(dir) = path.parent() else {
            return fallback;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return fallback;
        };

        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|candidate| candidate.is_file())
            .filter(|candidate| {
                let ext = candidate
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                IMAGE_EXTS.contains(&ext.as_str()) || AUDIO_EXTS.contains(&ext.as_str())
            })
            .collect();

        files.sort_by(|a, b| {
            let a_name = a.file_name().map(|s| s.to_string_lossy().to_string());
            let b_name = b.file_name().map(|s| s.to_string_lossy().to_string());
            natural_cmp(&a_name.unwrap_or_default(), &b_name.unwrap_or_default())
        });

        if files.is_empty() { fallback } else { files }
    }

    pub fn ensure_loaded(&mut self, ctx: &egui::Context) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.content = Some(Self::load_content(&self.path, ctx));
        self.title = None;
    }

    fn load_content(path: &Path, ctx: &egui::Context) -> ViewerContent {
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(err) => return ViewerContent::Failed(format!("无法读取文件：{err}")),
        };

        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_ext = FileExtension::from_str(&ext);

        if let Some(file_ext) = file_ext {
            if file_ext.get_file_type() == FileType::Audio {
                return ViewerContent::Audio;
            }
        }

        let decoded: Result<Vec<u8>, String> = match file_ext.filter(|ext| ext.is_encrypted()) {
            Some(file_ext) => {
                debug!("viewer: decrypting {:?} ({:?})", path, file_ext);
                match Decrypter::detect_key(&data, file_ext) {
                    Some(key) => {
                        let decrypter = Decrypter::new(Some(key));
                        match decrypter.decrypt(&data, file_ext) {
                            Ok(content) => Ok(decrypter
                                .restore_header(&content, file_ext)
                                .unwrap_or(content)),
                            Err(err) => Err(format!("解密失败：{err}")),
                        }
                    }
                    None => Err("未能从文件头识别出加密密钥（该文件可能用了自定义加密参数）".to_string()),
                }
            }
            None => Ok(data),
        };

        let bytes = match decoded {
            Ok(bytes) => bytes,
            Err(err) => {
                warn!("viewer: {} -> {}", path.display(), err);
                return ViewerContent::Failed(err);
            }
        };

        match image::load_from_memory(&bytes) {
            Ok(image) => {
                let rgba = image.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = rgba.as_flat_samples();
                let color_image =
                    egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                let texture = ctx.load_texture(
                    path.to_string_lossy(),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                ViewerContent::Image(LoadedImage { texture })
            }
            Err(err) => ViewerContent::Failed(format!("无法解码图片：{err}")),
        }
    }

    pub fn step(&mut self, delta: isize) {
        if self.siblings.len() < 2 {
            return;
        }
        let len = self.siblings.len() as isize;
        let next = (((self.index as isize + delta) % len) + len) % len;
        self.index = next as usize;
        self.path = self.siblings[self.index].clone();
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.content = None;
        self.dirty = true;
        self.title = None;
    }

}

/// Compare two file names in a human/Explorer-like way: "img2" before "img10".
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a = a.to_ascii_lowercase();
    let b = b.to_ascii_lowercase();
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    loop {
        match (a_chars.peek().copied(), b_chars.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a_char), Some(b_char)) => {
                if a_char.is_ascii_digit() && b_char.is_ascii_digit() {
                    let a_num = take_digits(&mut a_chars);
                    let b_num = take_digits(&mut b_chars);
                    let a_value: u128 = a_num.parse().unwrap_or(0);
                    let b_value: u128 = b_num.parse().unwrap_or(0);
                    match a_value.cmp(&b_value) {
                        Ordering::Equal => {
                            if a_num.len() != b_num.len() {
                                return a_num.len().cmp(&b_num.len());
                            }
                        }
                        other => return other,
                    }
                } else {
                    if a_char != b_char {
                        return a_char.cmp(&b_char);
                    }
                    a_chars.next();
                    b_chars.next();
                }
            }
        }
    }
}

fn take_digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    while let Some(ch) = chars.peek().copied() {
        if ch.is_ascii_digit() {
            out.push(ch);
            chars.next();
        } else {
            break;
        }
    }
    out
}
