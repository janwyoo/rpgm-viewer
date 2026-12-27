//! Standalone single-file viewer ("image viewer" mode).
//!
//! This mode is used when the executable is launched with a file path
//! (for example by double-clicking an encrypted RPG Maker asset in Explorer).
//! Instead of showing the full browser UI, it renders just the picture, with
//! keyboard/scroll navigation over the other viewable files in the same folder.

pub mod ui;

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use log::{debug, warn};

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
    /// Leave viewer mode, open the folder and start playing this audio file.
    PlayAudio(PathBuf),
    /// Leave viewer mode, open the folder and play this encrypted movie in
    /// the full interface's right-hand player.  The list follows the grid
    /// movie order so previous/next continue where the grid left off.
    PlayVideo {
        path: PathBuf,
        playlist: Vec<PathBuf>,
        /// Folder shown by the gallery; the full UI returns to the same root.
        folder: PathBuf,
    },
    /// Save the currently shown picture as PNG.
    SaveImage(PathBuf),
    /// Save every picture in this list as PNG into a folder.
    SaveBatch(Vec<PathBuf>),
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

/// Filmstrip thumbnail state for one sibling file.
pub enum ThumbState {
    Ready(egui::TextureHandle),
    Failed,
}

pub(crate) struct ThumbJob {
    index: usize,
    path: PathBuf,
}

type ThumbPayload = Option<(usize, usize, Vec<u8>)>;

const THUMB_MAX_W: u32 = 160;
const THUMB_MAX_H: u32 = 90;

/// Decoded result of a single asset.
use crate::components::asset_io::{decode_asset, Decoded};

/// Background worker: decrypt + decode + downscale the filmstrip thumbnails so
/// that browsing a folder with hundreds of assets never blocks the UI.
fn spawn_thumbnail_worker() -> (mpsc::Sender<ThumbJob>, mpsc::Receiver<(usize, ThumbPayload)>) {
    let (job_tx, job_rx) = mpsc::channel::<ThumbJob>();
    let (result_tx, result_rx) = mpsc::channel::<(usize, ThumbPayload)>();

    let spawned = std::thread::Builder::new()
        .name("viewer-thumbnails".to_owned())
        .spawn(move || {
            while let Ok(job) = job_rx.recv() {
                let payload = if crate::components::video::is_video_path(&job.path) {
                    // The thumbnail worker now also drives the embedded
                    // decoder: LQA1 is decrypted in memory, FFmpeg returns a
                    // small RGBA preview frame (20% into the clip).
                    match crate::components::video::video_thumbnail(
                        &job.path,
                        THUMB_MAX_W,
                        THUMB_MAX_H,
                    ) {
                        Ok((width, height, pixels)) => {
                            Some((width as usize, height as usize, pixels))
                        }
                        Err(err) => {
                            warn!("viewer: video thumbnail {:?} -> {}", job.path, err);
                            None
                        }
                    }
                } else {
                    match decode_asset(&job.path) {
                        Ok(Decoded::Image(image)) => {
                            let thumb = image.thumbnail(THUMB_MAX_W, THUMB_MAX_H);
                            let rgba = thumb.to_rgba8();
                            let (width, height) = rgba.dimensions();
                            Some((width as usize, height as usize, rgba.into_raw()))
                        }
                        _ => None,
                    }
                };
                if result_tx.send((job.index, payload)).is_err() {
                    break;
                }
            }
        });

    if let Err(err) = spawned {
        warn!("viewer: failed to start thumbnail worker: {err}");
    }

    (job_tx, result_rx)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Explorer-like tiled thumbnail grid for a whole folder.
    Gallery,
    /// Single picture with zoom / pan.
    Single,
}

pub struct ViewerSession {
    pub screen: Screen,
    pub folder: PathBuf,
    pub path: PathBuf,
    pub siblings: Vec<PathBuf>,
    pub index: usize,
    /// Keyboard cursor in the gallery (the tile arrows move around).
    pub focus: usize,
    /// Tiles highlighted by Ctrl/Shift click or Alt+A.
    selection: BTreeSet<usize>,
    /// Where a Shift-range selection starts.
    anchor: usize,
    /// Column count of the last gallery layout (needed for arrow navigation).
    pub columns: usize,
    pub tile_size: f32,
    pub content: Option<ViewerContent>,
    /// Zoom multiplier relative to "fit to window" (1.0 == fitted).
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub action: Option<ViewerAction>,
    /// Scale that maps texture pixels to screen pixels in the current frame.
    pub fit_scale: f32,
    thumbs: HashMap<usize, ThumbState>,
    requested: HashSet<usize>,
    thumb_tx: Option<mpsc::Sender<ThumbJob>>,
    thumb_rx: Option<mpsc::Receiver<(usize, ThumbPayload)>>,
    from_gallery: bool,
    scroll_selected: bool,
    title: Option<String>,
    dirty: bool,
}

impl ViewerSession {
    fn init(path: PathBuf, tile_size: f32) -> Self {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        let folder = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.clone());
        let (thumb_tx, thumb_rx) = spawn_thumbnail_worker();
        Self {
            screen: Screen::Single,
            folder,
            path,
            siblings: Vec::new(),
            index: 0,
            focus: 0,
            selection: BTreeSet::new(),
            anchor: 0,
            columns: 1,
            tile_size,
            content: None,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            action: None,
            fit_scale: 1.0,
            thumbs: HashMap::new(),
            requested: HashSet::new(),
            thumb_tx: Some(thumb_tx),
            thumb_rx: Some(thumb_rx),
            from_gallery: false,
            scroll_selected: false,
            title: None,
            dirty: true,
        }
    }

    /// Open a single file: show it right away, paging through its siblings.
    pub fn from_file(path: PathBuf) -> Self {
        let mut session = Self::init(path, 128.0);
        session.refresh_siblings(true);
        session
    }

    /// Open a folder: start in the tiled gallery.
    pub fn from_folder(folder: PathBuf) -> Self {
        let mut session = Self::init(folder, 128.0);
        session.siblings = Self::collect_gallery(&session.path);
        session.folder = session.path.clone();
        session.screen = Screen::Gallery;
        session.focus = 0;
        session.index = 0;
        session.dirty = false;
        session
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    fn refresh_siblings(&mut self, include_audio: bool) {
        let parent = self
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.path.clone());
        let files = Self::collect_in_dir(&parent, include_audio);
        if files.is_empty() {
            self.siblings = vec![self.path.clone()];
            self.index = 0;
            return;
        }
        self.index = files
            .iter()
            .position(|candidate| candidate == &self.path)
            .unwrap_or(0);
        self.siblings = files;
    }

    /// Viewable files directly inside `dir`, in natural (numeric-aware) order.
    fn collect_in_dir(dir: &Path, include_audio: bool) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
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
                IMAGE_EXTS.contains(&ext.as_str())
                    || (include_audio
                        && (AUDIO_EXTS.contains(&ext.as_str())
                            || crate::components::video::is_video_path(candidate)))
            })
            .collect();

        files.sort_by(|a, b| {
            let a_name = a.file_name().map(|s| s.to_string_lossy().to_string());
            let b_name = b.file_name().map(|s| s.to_string_lossy().to_string());
            natural_cmp(&a_name.unwrap_or_default(), &b_name.unwrap_or_default())
        });

        files
    }

    /// Gallery listing: direct images/audio/video plus encrypted videos below
    /// subdirectories.  The latter makes one gallery over `www\movies` show
    /// all 213 clips instead of only the single file at the root.  Images and
    /// audio keep their previous direct-folder semantics.
    fn collect_gallery(root: &Path) -> Vec<PathBuf> {
        let mut files = Self::collect_in_dir(root, true);
        let mut nested_videos = Vec::new();
        fn visit(dir: &Path, nested: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            let mut folders = Vec::new();
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.is_file()
                    && crate::components::video::is_video_path(&path)
                {
                    nested.push(path);
                }
            }
            folders.sort_by_key(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().to_ascii_lowercase())
            });
            for folder in folders {
                visit(&folder, nested);
            }
        }
        let mut subfolders = Vec::new();
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.filter_map(Result::ok) {
                if entry.path().is_dir() {
                    subfolders.push(entry.path());
                }
            }
        }
        subfolders.sort_by_key(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
        });
        for subfolder in subfolders {
            visit(&subfolder, &mut nested_videos);
        }
        nested_videos.sort_by(|a, b| {
            let a = a
                .strip_prefix(root)
                .unwrap_or(a)
                .to_string_lossy()
                .replace('\\', "/");
            let b = b
                .strip_prefix(root)
                .unwrap_or(b)
                .to_string_lossy()
                .replace('\\', "/");
            natural_cmp(&a, &b)
        });
        files.extend(nested_videos);
        files
    }

    pub fn ensure_loaded(&mut self, ctx: &egui::Context) {
        if self.screen != Screen::Single || !self.dirty {
            return;
        }
        self.dirty = false;
        self.content = Some(match decode_asset(&self.path) {
            Ok(Decoded::Image(image)) => {
                let rgba = image.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = rgba.as_flat_samples();
                let color_image =
                    egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                let texture = ctx.load_texture(
                    self.path.to_string_lossy(),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                ViewerContent::Image(LoadedImage { texture })
            }
            Ok(Decoded::Audio) => ViewerContent::Audio,
            Err(err) => {
                warn!("viewer: {} -> {}", self.path.display(), err);
                ViewerContent::Failed(err)
            }
        });
        self.title = None;
    }

    /// Ask the background worker for thumbnails of the given sibling indices.
    pub fn request_thumbnails(&mut self, indices: &[usize]) {
        let Some(tx) = self.thumb_tx.as_ref() else {
            return;
        };
        for &index in indices {
            if index >= self.siblings.len()
                || self.thumbs.contains_key(&index)
                || !self.requested.insert(index)
            {
                continue;
            }
            let _ = tx.send(ThumbJob {
                index,
                path: self.siblings[index].clone(),
            });
        }
    }

    /// Collect finished thumbnails and turn them into textures (UI thread only).
    pub fn poll_thumbnails(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.thumb_rx.as_ref() else {
            return;
        };
        let mut received = Vec::new();
        while let Ok(message) = rx.try_recv() {
            received.push(message);
        }
        for (index, payload) in received {
            match payload {
                Some((width, height, data)) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &data);
                    let texture = ctx.load_texture(
                        format!("viewer_thumb_{index}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.thumbs.insert(index, ThumbState::Ready(texture));
                }
                None => {
                    self.thumbs.insert(index, ThumbState::Failed);
                }
            }
        }
    }

    pub fn thumb(&self, index: usize) -> Option<&egui::TextureHandle> {
        match self.thumbs.get(&index) {
            Some(ThumbState::Ready(texture)) => Some(texture),
            _ => None,
        }
    }

    /// Open one gallery tile in the single-picture screen.
    pub fn open_single(&mut self, index: usize) {
        if index >= self.siblings.len() {
            return;
        }
        self.index = index;
        self.focus = index;
        if !self.selection.contains(&index) {
            self.selection.clear();
            self.selection.insert(index);
            self.anchor = index;
        }
        self.path = self.siblings[index].clone();
        self.screen = Screen::Single;
        self.from_gallery = true;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.content = None;
        self.dirty = true;
        self.title = None;
    }

    pub fn back_to_gallery(&mut self) {
        if self.siblings.is_empty() {
            return;
        }
        self.screen = Screen::Gallery;
        self.focus = self.index;
        if !self.selection.contains(&self.index) {
            self.selection.clear();
            self.selection.insert(self.index);
            self.anchor = self.index;
        }
        self.scroll_selected = true;
        self.dirty = false;
        self.content = None;
        self.title = None;
    }

    // ---------------------------------------------------------- selection

    /// Highlight one tile (replacing any previous selection).
    pub fn select_only(&mut self, index: usize) {
        if index >= self.siblings.len() {
            return;
        }
        self.focus = index;
        self.anchor = index;
        self.selection.clear();
        self.selection.insert(index);
        self.scroll_selected = true;
    }

    /// Ctrl+click: add/remove one tile from the selection.
    pub fn toggle_selection(&mut self, index: usize) {
        if index >= self.siblings.len() {
            return;
        }
        self.focus = index;
        if !self.selection.remove(&index) {
            self.selection.insert(index);
        }
        self.anchor = index;
        self.scroll_selected = true;
    }

    /// Shift+click: select the range between the anchor and `index`.
    pub fn select_range_to(&mut self, index: usize) {
        if index >= self.siblings.len() {
            return;
        }
        let (low, high) = if self.anchor <= index {
            (self.anchor, index)
        } else {
            (index, self.anchor)
        };
        self.selection.clear();
        for tile in low..=high {
            self.selection.insert(tile);
        }
        self.focus = index;
        self.scroll_selected = true;
    }

    /// Alt+A / Ctrl+A: everything.
    pub fn select_all(&mut self) {
        self.selection = (0..self.siblings.len()).collect();
        self.scroll_selected = true;
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selection.contains(&index)
    }

    pub fn selection_len(&self) -> usize {
        self.selection.len()
    }

    /// Selected pictures as paths, in gallery order.
    pub fn selected_sources(&self) -> Vec<PathBuf> {
        self.selection
            .iter()
            .filter_map(|index| self.siblings.get(*index))
            .filter(|path| crate::components::asset_io::is_image_path(path))
            .cloned()
            .collect()
    }

    /// Switch this session to another folder (indices change, so drop thumbs).
    pub fn open_folder(&mut self, folder: PathBuf) {
        let Ok(folder) = std::fs::canonicalize(&folder) else {
            return;
        };
        self.siblings = Self::collect_gallery(&folder);
        self.folder = folder.clone();
        self.path = folder;
        self.screen = Screen::Gallery;
        self.index = 0;
        self.focus = 0;
        self.anchor = 0;
        self.selection.clear();
        self.dirty = false;
        self.content = None;
        self.thumbs.clear();
        self.requested.clear();
        self.title = None;
    }

    pub fn folder_name(&self) -> String {
        self.folder
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.folder.display().to_string())
    }



    pub fn step(&mut self, delta: isize) {
        if self.siblings.len() < 2 {
            return;
        }
        let len = self.siblings.len() as isize;
        let next = (((self.index as isize + delta) % len) + len) % len;
        self.index = next as usize;
        self.focus = self.index;
        self.selection.clear();
        self.selection.insert(self.index);
        self.anchor = self.index;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_gallery() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};

        // Each test gets its own folder: the suite runs in parallel, so a shared
        // per-process path made these tests delete each other's files.
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rpgm-viewer-select-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.png_", "b.png_", "c.rpgmvp"] {
            std::fs::write(dir.join(name), b"stub").unwrap();
        }
        dir
    }

    fn session() -> ViewerSession {
        let dir = temp_gallery();
        let mut session = ViewerSession::from_folder(dir.clone());
        session.siblings = ViewerSession::collect_in_dir(&dir, false);
        session
    }

    #[test]
    fn ctrl_click_toggles_membership() {
        let mut session = session();
        session.toggle_selection(0);
        assert!(session.is_selected(0));
        session.toggle_selection(2);
        assert_eq!(session.selection_len(), 2);
        session.toggle_selection(0);
        assert!(!session.is_selected(0));
        assert_eq!(session.selection_len(), 1);
        assert!(session.is_selected(2));
    }

    #[test]
    fn shift_click_selects_a_range_in_both_directions() {
        let mut session = session();
        session.select_only(1);
        session.select_range_to(2);
        assert_eq!(session.selection_len(), 2);
        assert!(session.is_selected(1) && session.is_selected(2));

        session.select_only(2);
        session.select_range_to(0);
        assert_eq!(session.selection_len(), 3);
    }

    #[test]
    fn select_all_covers_every_tile() {
        let mut session = session();
        session.select_all();
        assert_eq!(session.selection_len(), 3);
        assert_eq!(session.selected_sources().len(), 3);
    }

    #[test]
    fn opening_a_tile_keeps_a_multi_selection() {
        let mut session = session();
        session.select_all();
        session.open_single(1);
        assert_eq!(session.selection_len(), 3, "selection survives the preview");

        session.select_only(2);
        session.open_single(0);
        assert_eq!(session.selection_len(), 1, "opening outside selects just it");
        assert!(session.is_selected(0));
    }

    #[test]
    fn selected_sources_are_images_only() {
        let mut session = session();
        session.siblings.push(session.folder.join("song.ogg_"));
        let audio_index = session.siblings.len() - 1;
        session.select_only(0);
        session.toggle_selection(audio_index);
        assert_eq!(session.selection_len(), 2);
        assert_eq!(session.selected_sources().len(), 1, "audio is skipped");
    }
}

