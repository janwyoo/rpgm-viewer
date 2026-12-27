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
use std::time::{Duration, Instant};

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
    /// Activate a music tile from the gallery: keep the gallery's recursive
    /// audio order as the playlist and return to the same folder in full UI.
    PlayAudioList {
        path: PathBuf,
        playlist: Vec<PathBuf>,
        folder: PathBuf,
    },
    /// Leave viewer mode, open the folder and play this encrypted movie in
    /// the full interface's right-hand player.  The list follows the grid
    /// movie order so previous/next continue where the grid left off.
    PlayVideo {
        path: PathBuf,
        playlist: Vec<PathBuf>,
        /// Folder shown by the gallery; the full UI returns to the same root.
        folder: PathBuf,
    },
    /// Quick-save the current medium to the per-user default export folder.
    SaveCurrent(PathBuf),
    /// "Save as": choose a destination for the current medium.
    SaveImageAs(PathBuf),
    /// Batch-save selected media into a chosen folder.
    SaveBatch(Vec<PathBuf>),
    /// Close the window.
    Close,
}

pub struct LoadedImage {
    pub texture: egui::TextureHandle,
}

/// One already-decrypted, already-uploaded frame in a picture sequence.
pub enum SequenceFrame {
    Ready(LoadedImage),
    Failed(String),
}

/// Lightweight slideshow state for a sequence of selected gallery pictures.
///
/// Every frame is decoded and uploaded once before the preview starts, so
/// advancing a frame only swaps an in-memory texture: no disk reads, decrypts
/// or allocations happen on the playback timer.  Timing is driven by egui's
/// repaint scheduling and an `Instant` accumulator; there is no background
/// thread to stop and dropping the sequence releases all cached textures.
pub struct ImageSequence {
    pub paths: Vec<PathBuf>,
    frames: Vec<SequenceFrame>,
    pub current: usize,
    pub playing: bool,
    pub looping: bool,
    pub fps: u32,
    /// Text being edited in the control bar's custom-FPS box.  It can be
    /// temporarily empty or unparsable; playback always follows `fps`.
    fps_input: String,
    accumulator: Duration,
    last_tick: Instant,
}

pub const SEQUENCE_FPS_OPTIONS: [u32; 8] = [1, 2, 5, 10, 12, 15, 24, 30];
pub const SEQUENCE_DEFAULT_FPS: u32 = 12;
pub const SEQUENCE_MIN_FPS: u32 = 1;
/// Four milliseconds per frame or slower.  Besides being a practical slideshow
/// ceiling, this keeps the timer's frame duration safely away from zero.
pub const SEQUENCE_MAX_FPS: u32 = 240;

/// Active rubber-band selection anchored in the scrollable content's
/// coordinate space.  Keeping the anchor in content coordinates means edge
/// auto-scroll expands the same logical rectangle instead of dragging the
/// outline away from the tiles under it.  The marquee is preview-only: the
/// session's selection is not touched until the primary button is released.
pub struct GalleryMarquee {
    origin_content: egui::Pos2,
    origin_screen: egui::Pos2,
    /// Ctrl/Command at press time: toggle against the original selection.
    additive: bool,
    baseline: BTreeSet<usize>,
    /// Content-space rectangles of tiles that were laid out while this drag
    /// was alive.  Hit testing at release uses this geometry, so rows reached
    /// through edge auto-scroll still count after they leave the viewport.
    seen_rects: HashMap<usize, egui::Rect>,
    /// Latest pointer position in content coordinates.  At release this is
    /// the final corner of the outline (a plain click stays at the origin).
    current_content: egui::Pos2,
    /// Becomes true only after the pointer moves beyond the click threshold.
    active: bool,
    last_scroll_tick: Instant,
}

impl ImageSequence {
    fn new(paths: Vec<PathBuf>, frames: Vec<SequenceFrame>) -> Self {
        Self {
            paths,
            frames,
            current: 0,
            playing: true,
            looping: true,
            fps: SEQUENCE_DEFAULT_FPS,
            fps_input: SEQUENCE_DEFAULT_FPS.to_string(),
            accumulator: Duration::ZERO,
            last_tick: Instant::now(),
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn frame(&self, index: usize) -> Option<&SequenceFrame> {
        self.frames.get(index)
    }

    pub fn frame_duration(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.fps.max(1) as f64)
    }

    fn go_next(&mut self) -> bool {
        if self.current + 1 < self.len() {
            self.current += 1;
            true
        } else if self.looping && !self.frames.is_empty() {
            self.current = 0;
            true
        } else {
            false
        }
    }

    /// Advance the timer driven playback.  Accumulating elapsed time (instead
    /// of incrementing on every repaint) keeps the chosen FPS stable when the
    /// UI is repainted for mouse movement or resize events.
    fn advance_at(&mut self, now: Instant) {
        if !self.playing {
            self.last_tick = now;
            self.accumulator = Duration::ZERO;
            return;
        }
        // If the window was suspended/minimized for a long time, resume from a
        // bounded catch-up window instead of spinning through thousands of
        // missed frames in a single repaint.
        let elapsed = now
            .saturating_duration_since(self.last_tick)
            .min(Duration::from_secs(1));
        self.last_tick = now;
        self.accumulator = self.accumulator.saturating_add(elapsed);
        let frame_time = self.frame_duration();
        loop {
            if self.accumulator < frame_time {
                break;
            }
            self.accumulator -= frame_time;
            if !self.go_next() {
                self.playing = false;
                self.accumulator = Duration::ZERO;
                break;
            }
        }
    }

    fn restart_phase(&mut self) {
        self.accumulator = Duration::ZERO;
        self.last_tick = Instant::now();
    }

    pub fn toggle_playing(&mut self) {
        if self.playing {
            self.playing = false;
            self.accumulator = Duration::ZERO;
        } else {
            // Pressing Play on a finished non-looping sequence replays it.
            if !self.looping && self.current + 1 >= self.len() {
                self.current = 0;
            }
            self.playing = true;
            self.accumulator = Duration::ZERO;
        }
        self.last_tick = Instant::now();
    }

    pub fn next_frame(&mut self) {
        if self.current + 1 < self.len() {
            self.current += 1;
        } else if self.looping && !self.frames.is_empty() {
            self.current = 0;
        }
        self.restart_phase();
    }

    pub fn previous_frame(&mut self) {
        if self.current > 0 {
            self.current -= 1;
        } else if self.looping && !self.frames.is_empty() {
            self.current = self.len() - 1;
        }
        self.restart_phase();
    }

    pub fn set_fps(&mut self, fps: u32) {
        let fps = fps.clamp(SEQUENCE_MIN_FPS, SEQUENCE_MAX_FPS);
        // Preset buttons and custom text share one displayed value.
        self.fps_input = fps.to_string();
        if fps == self.fps {
            return;
        }
        // Keep the same fraction of progress through the current frame when
        // changing speed while playing, without emitting an immediate jump.
        let fraction = if self.playing {
            (self.accumulator.as_secs_f64() / self.frame_duration().as_secs_f64()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.fps = fps;
        self.accumulator = self.frame_duration().mul_f64(fraction);
        self.last_tick = Instant::now();
    }

    /// Apply text typed into the custom-FPS box on every edit.
    ///
    /// Empty or invalid text is a transient editing state: the box keeps the
    /// user's draft so it can be corrected, while the last valid rate keeps
    /// playing.  Focus loss / Enter restores the canonical active value.  A
    /// pasted invalid string never alters the rate either.  In-range integers
    /// take effect immediately; all-digit out-of-range values are clamped to
    /// 1..=240 and normalized to the value that is actually driving playback.
    pub fn edit_fps_input(&mut self, text: &str) {
        if text.is_empty() {
            self.fps_input.clear();
            return;
        }
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            // Keep temporary invalid drafts (for example "-", "18." or a
            // mistyped letter) visible and editable.  They are harmless:
            // `fps`, `frame_duration` and timers still use the last valid rate.
            self.fps_input = text.to_owned();
            return;
        }
        let requested = text.parse::<u64>().unwrap_or(u64::MAX);
        let clamped = requested.clamp(SEQUENCE_MIN_FPS as u64, SEQUENCE_MAX_FPS as u64) as u32;
        self.set_fps(clamped);
    }

    /// Leaving the box (or pressing Enter) replaces an empty/invalid draft
    /// with the canonical number that is actually driving playback.
    pub fn finish_fps_input(&mut self) {
        self.fps_input = self.fps.to_string();
    }

    pub fn toggle_looping(&mut self) {
        self.looping = !self.looping;
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Explorer-like tiled thumbnail grid for a whole folder.
    Gallery,
    /// Single picture with zoom / pan.
    Single,
    /// Selected pictures played as a timed animation / flipbook.
    Sequence,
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
    sequence: Option<ImageSequence>,
    marquee: Option<GalleryMarquee>,
    gallery_inner_rect: egui::Rect,
    thumbs: HashMap<usize, ThumbState>,
    requested: HashSet<usize>,
    thumb_tx: Option<mpsc::Sender<ThumbJob>>,
    thumb_rx: Option<mpsc::Receiver<(usize, ThumbPayload)>>,
    from_gallery: bool,
    scroll_selected: bool,
    /// Last observed vertical scroll offset of the gallery.  A snapshot is
    /// restored after returning from the independent viewer, without
    /// recreating the session or its loaded thumbnails.
    gallery_scroll: egui::Vec2,
    restore_scroll: Option<egui::Vec2>,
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
            sequence: None,
            marquee: None,
            gallery_inner_rect: egui::Rect::NOTHING,
            thumbs: HashMap::new(),
            requested: HashSet::new(),
            thumb_tx: Some(thumb_tx),
            thumb_rx: Some(thumb_rx),
            from_gallery: false,
            scroll_selected: false,
            gallery_scroll: egui::Vec2::ZERO,
            restore_scroll: None,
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

    /// Gallery listing: direct images/audio/video plus **all** audio and video
    /// below subdirectories.  This makes one gallery over `www\movies` show
    /// all 213 clips and one over `www\audio` show all 1,122 encrypted music
    /// and sound files although its audio lives in bgm/Bgms/bgs/me/se.
    /// Images keep their previous direct-folder semantics.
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
                    && (crate::components::video::is_video_path(&path)
                        || crate::components::audio::is_audio_path(&path))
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
                ViewerContent::Image(Self::upload_picture(&self.path, image, ctx))
            }
            Ok(Decoded::Audio) => ViewerContent::Audio,
            Err(err) => {
                warn!("viewer: {} -> {}", self.path.display(), err);
                ViewerContent::Failed(err)
            }
        });
        self.title = None;
    }

    /// Shared by the zoomable single-image viewer and sequence frame cache.
    /// RGBA is uploaded unmultiplied so transparent PNG pixels blend over the
    /// dark canvas without black fringes.
    fn upload_picture(
        path: &Path,
        image: image::DynamicImage,
        ctx: &egui::Context,
    ) -> LoadedImage {
        let rgba = image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let pixels = rgba.as_flat_samples();
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
        let texture = ctx.load_texture(
            path.to_string_lossy(),
            color_image,
            egui::TextureOptions::LINEAR,
        );
        LoadedImage { texture }
    }

    /// Start a lightweight animation from the currently selected pictures in
    /// gallery order.  Mixed selections simply contribute their images.
    pub fn start_sequence(&mut self, ctx: &egui::Context) -> bool {
        if self.screen != Screen::Gallery {
            return false;
        }
        let sources = self.selected_sources();
        if sources.len() < 2 {
            return false;
        }
        let frames: Vec<SequenceFrame> = sources
            .iter()
            .map(|path| match decode_asset(path) {
                Ok(Decoded::Image(image)) => {
                    SequenceFrame::Ready(Self::upload_picture(path, image, ctx))
                }
                Ok(Decoded::Audio) => SequenceFrame::Failed("这不是图片".to_string()),
                Err(err) => {
                    warn!("viewer sequence: {} -> {}", path.display(), err);
                    SequenceFrame::Failed(err)
                }
            })
            .collect();
        let first = self
            .siblings
            .iter()
            .position(|candidate| candidate == &sources[0])
            .unwrap_or(0);
        self.index = first;
        self.focus = first;
        self.path = sources[0].clone();
        self.sequence = Some(ImageSequence::new(sources, frames));
        self.marquee = None;
        self.screen = Screen::Sequence;
        self.from_gallery = true;
        self.restore_scroll = Some(self.gallery_scroll);
        self.scroll_selected = false;
        self.dirty = false;
        self.content = None;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.title = None;
        true
    }

    pub fn sequence(&self) -> Option<&ImageSequence> {
        self.sequence.as_ref()
    }

    pub fn sequence_mut(&mut self) -> Option<&mut ImageSequence> {
        self.sequence.as_mut()
    }

    /// Open-media (audio/video) screens are players rendered by the app from
    /// the same ViewerSession; they must not try to decode as a still image.
    pub fn external_media_kind(&self) -> Option<crate::components::asset_io::MediaKind> {
        use crate::components::asset_io::MediaKind;
        if self.screen != Screen::Single {
            return None;
        }
        match MediaKind::of_path(&self.path) {
            Some(kind @ (MediaKind::Audio | MediaKind::Video)) => Some(kind),
            _ => None,
        }
    }

    /// Whether the independent screen was opened from a grid and its back
    /// button should be labelled "← 网格" (standalone file viewing says "网格").
    pub fn has_gallery_return(&self) -> bool {
        self.from_gallery
    }

    /// Right click or Escape in any independent viewer opened from the grid
    /// returns to the same live gallery session.
    pub fn return_requested(&mut self, ctx: &egui::Context) -> bool {
        if !matches!(self.screen, Screen::Single | Screen::Sequence) || !self.from_gallery {
            return false;
        }
        let requested = ctx.input(|input| {
            input.key_pressed(egui::Key::Escape)
                || input.pointer.button_clicked(egui::PointerButton::Secondary)
        });
        if requested {
            self.back_to_gallery();
            ctx.request_repaint();
        }
        requested
    }

    /// Draw only the floating type-aware menu over an audio/video player.
    pub fn show_external_toolbar(&mut self, ctx: &egui::Context) {
        self.update_window_title(ctx);
        let rect = ctx.content_rect();
        self.draw_single_toolbar(ctx, rect);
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
        self.marquee = None;
        self.from_gallery = true;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.content = None;
        self.dirty = true;
        self.title = None;
        self.restore_scroll = Some(self.gallery_scroll);
        self.scroll_selected = false;
    }

    pub fn back_to_gallery(&mut self) {
        if self.siblings.is_empty() {
            return;
        }
        self.screen = Screen::Gallery;
        // Dropping the sequence drops every cached TextureHandle and its
        // repaint timer immediately; the gallery's own thumbnails stay alive.
        self.sequence = None;
        self.marquee = None;
        self.focus = self.index;
        if !self.selection.contains(&self.index) {
            self.selection.clear();
            self.selection.insert(self.index);
            self.anchor = self.index;
        }
        self.restore_scroll = Some(self.gallery_scroll);
        self.scroll_selected = false;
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
    }

    /// Select the tile under a right click without forcing the scroll area to
    /// re-center it (a context menu must not move the grid under the pointer).
    pub fn select_only_in_place(&mut self, index: usize) {
        if index >= self.siblings.len() {
            return;
        }
        self.focus = index;
        self.anchor = index;
        self.selection.clear();
        self.selection.insert(index);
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
    }

    /// Alt+A / Ctrl+A: everything.
    pub fn select_all(&mut self) {
        self.selection = (0..self.siblings.len()).collect();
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

    /// All selected grid items (images, audio and video), in gallery order.
    pub fn selected_media(&self) -> Vec<PathBuf> {
        self.selection
            .iter()
            .filter_map(|index| self.siblings.get(*index))
            .filter(|path| crate::components::asset_io::MediaKind::of_path(path).is_some())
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
        self.sequence = None;
        self.marquee = None;
        self.thumbs.clear();
        self.requested.clear();
        self.gallery_scroll = egui::Vec2::ZERO;
        self.restore_scroll = None;
        self.scroll_selected = false;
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

    /// Previous/next inside the independent viewer stays on the current media
    /// type (pictures among pictures, music among music, movies among movies).
    /// This mirrors each player's own transport and avoids switching renderer
    /// silently while the user is viewing one kind of media.
    pub fn step_in_kind(&mut self, delta: isize) {
        if self.siblings.len() < 2 {
            return;
        }
        let Some(kind) = crate::components::asset_io::MediaKind::of_path(&self.path) else {
            return;
        };
        let indices: Vec<usize> = self
            .siblings
            .iter()
            .enumerate()
            .filter_map(|(index, path)| {
                (crate::components::asset_io::MediaKind::of_path(path) == Some(kind)).then_some(index)
            })
            .collect();
        let Some(position) = indices.iter().position(|index| *index == self.index) else {
            return;
        };
        let len = indices.len() as isize;
        let wrapped = (((position as isize + delta) % len) + len) % len;
        let next = indices[wrapped as usize];
        self.follow_media_path(&self.siblings[next].clone());
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.content = None;
        self.dirty = true;
        self.title = None;
        self.restore_scroll = Some(self.gallery_scroll);
    }

    /// Keep the lightweight viewer's path/index/selection in sync when the
    /// reused audio/video player advances to another gallery sibling.
    pub fn follow_media_path(&mut self, path: &Path) {
        if let Some(index) = self.siblings.iter().position(|candidate| candidate == path) {
            self.index = index;
            self.focus = index;
            self.anchor = index;
            self.selection.clear();
            self.selection.insert(index);
            self.path = self.siblings[index].clone();
            self.title = None;
            self.scroll_selected = false;
        }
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

    #[test]
    fn gallery_recurses_audio_from_game_subfolders_and_keeps_video() {
        let root = std::env::temp_dir().join(format!("rpgm-gallery-audio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for directory in ["bgm", "Bgms", "se", "sub"] {
            std::fs::create_dir_all(root.join(directory)).unwrap();
        }
        for rel in [
            "root.mp3", "bgm/a.ogg", "Bgms/c.wav", "se/b.ogg", "sub/clip.webm",
            "sub/not-a-tile.png", "sub/readme.txt",
        ] {
            std::fs::write(root.join(rel), b"placeholder").unwrap();
        }
        let canonical_root = std::fs::canonicalize(&root).unwrap();
        let gallery = ViewerSession::from_folder(root.clone());
        let rel: Vec<String> = gallery
            .siblings
            .iter()
            .map(|path| path.strip_prefix(&canonical_root).unwrap_or(path).to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(gallery.siblings.len(), 5);
        assert_eq!(rel[0], "root.mp3", "direct root audio stays first");
        let root_audio = canonical_root.join("root.mp3");
        assert!(gallery.siblings.iter().filter(|p| *p != &root_audio).all(|p| {
            crate::components::audio::is_audio_path(p) || crate::components::video::is_video_path(p)
        }));
        for name in ["a.ogg", "c.wav", "b.ogg", "clip.webm"] {
            assert!(rel.iter().any(|p| p.ends_with(name)), "missing recursive tile {name}: {rel:?}");
        }
        assert!(!rel.iter().any(|p| p.ends_with(".png") || p.ends_with(".txt")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn uniform_session_keeps_grid_state_and_navigates_within_media_type() {
        let root = std::env::temp_dir().join(format!("rpgm-uniform-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for rel in ["a.png", "b.png", "track1.ogg", "track2.ogg", "clip1.webm", "clip2.webm"] {
            std::fs::write(root.join(rel), b"stub").unwrap();
        }
        let mut session = ViewerSession::from_folder(root.clone());
        assert_eq!(session.siblings.len(), 6);
        // A multi-selection and an arbitrary scroll offset belong to the live grid.
        session.selection.clear();
        for index in [1, 3, 5] {
            session.selection.insert(index);
        }
        session.anchor = 5;
        session.gallery_scroll = egui::Vec2::new(0.0, 137.0);
        session.scroll_selected = false;
        let audio_index = session.siblings.iter().position(|p| p.ends_with("track2.ogg")).unwrap();
        session.open_single(audio_index);
        assert_eq!(session.external_media_kind(), Some(crate::components::asset_io::MediaKind::Audio));
        assert_eq!(session.selection_len(), 3, "opening a selected tile must preserve multi-selection");
        assert_eq!(session.restore_scroll, Some(egui::Vec2::new(0.0, 137.0)));
        assert!(!session.scroll_selected);
        let siblings_ptr = session.siblings.as_ptr();
        session.back_to_gallery();
        assert_eq!(session.screen, Screen::Gallery);
        assert_eq!(session.siblings.as_ptr(), siblings_ptr, "return reuses the same list, no reload");
        assert_eq!(session.selection_len(), 3);
        assert_eq!(session.restore_scroll, Some(egui::Vec2::new(0.0, 137.0)));
        assert!(!session.scroll_selected, "return must not re-center or reset the scroll");

        // Viewer navigation stays inside the current media kind and wraps.
        session.open_single(audio_index);
        session.step_in_kind(1);
        assert!(session.path.ends_with("track1.ogg"), "audio wraps among audio only");
        assert_eq!(session.external_media_kind(), Some(crate::components::asset_io::MediaKind::Audio));
        session.step_in_kind(-1);
        assert!(session.path.ends_with("track2.ogg"));
        let video_index = session.siblings.iter().position(|p| p.ends_with("clip1.webm")).unwrap();
        let video_path = session.siblings[video_index].clone();
        session.follow_media_path(&video_path);
        session.step_in_kind(1);
        assert!(session.path.ends_with("clip2.webm"));
        session.step_in_kind(1);
        assert!(session.path.ends_with("clip1.webm"));
        assert_eq!(session.external_media_kind(), Some(crate::components::asset_io::MediaKind::Video));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn picture_sequence_caches_frames_and_honours_timing_controls() {
        let root = std::env::temp_dir().join(format!("rpgm-sequence-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for (name, width, height) in [
            ("frame1.png", 16_u32, 24_u32),
            ("frame2.png", 40, 18),
            ("frame3.png", 24, 24),
        ] {
            image::DynamicImage::new_rgba8(width, height)
                .save(root.join(name))
                .unwrap();
        }
        std::fs::write(root.join("note.ogg"), b"OggS").unwrap();

        let mut session = ViewerSession::from_folder(root.clone());
        assert_eq!(session.screen, Screen::Gallery);
        assert!(!session.start_sequence(&egui::Context::default()), "no selection");
        let image_indices: Vec<usize> = session
            .siblings
            .iter()
            .enumerate()
            .filter_map(|(index, path)| crate::components::asset_io::is_image_path(path).then_some(index))
            .collect();
        assert_eq!(image_indices.len(), 3);
        session.select_only(image_indices[1]);
        assert!(!session.start_sequence(&egui::Context::default()), "at least two pictures required");
        session.selection = image_indices.iter().copied().collect();
        session.selection.insert(3); // audio selected too: only pictures belong in the animation
        session.gallery_scroll = egui::Vec2::new(0.0, 88.0);
        session.scroll_selected = false;
        assert!(session.start_sequence(&egui::Context::default()));
        assert_eq!(session.screen, Screen::Sequence);
        assert_eq!(session.restore_scroll, Some(egui::Vec2::new(0.0, 88.0)));
        assert_eq!(session.selection_len(), 4, "grid multi-selection survives preview");
        let siblings_ptr = session.siblings.as_ptr();
        let sequence = session.sequence.as_mut().unwrap();
        let names: Vec<String> = sequence
            .paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["frame1.png", "frame2.png", "frame3.png"], "grid order, pictures only");
        assert!(sequence.frames.iter().all(|frame| matches!(frame, SequenceFrame::Ready(_))));
        assert!(sequence.playing && sequence.looping);
        assert_eq!(sequence.fps, SEQUENCE_DEFAULT_FPS);
        assert_eq!(sequence.len(), 3);

        // 12 FPS: 83.33 ms per frame. Elapsed time accumulates independently
        // of how often egui happens to repaint.
        let t0 = sequence.last_tick;
        sequence.advance_at(t0 + Duration::from_millis(80));
        assert_eq!(sequence.current, 0, "less than one frame elapsed");
        sequence.advance_at(t0 + Duration::from_millis(170));
        assert_eq!(sequence.current, 2, "170 ms covers two 12-FPS frames");
        sequence.advance_at(t0 + Duration::from_millis(260));
        assert_eq!(sequence.current, 0, "default looping wraps to the first frame");
        assert!(sequence.playing);

        // Pause freezes both frame index and the timer; a late repaint does not
        // catch up when resumed.
        sequence.toggle_playing();
        assert!(!sequence.playing);
        let paused = sequence.current;
        sequence.advance_at(t0 + Duration::from_secs(30));
        assert_eq!(sequence.current, paused);
        assert_eq!(sequence.accumulator, Duration::ZERO);

        // Change speed while playing: 2 FPS = 500 ms per frame.
        sequence.set_fps(2);
        sequence.playing = true;
        sequence.current = 0;
        sequence.accumulator = Duration::ZERO;
        sequence.last_tick = t0;
        sequence.advance_at(t0 + Duration::from_millis(600));
        assert_eq!(sequence.current, 1, "one slow frame advanced in 600 ms at 2 FPS");
        // Raising to 30 FPS takes effect immediately and resets phase sensibly.
        sequence.set_fps(30);
        assert_eq!(sequence.fps, 30);
        assert_eq!(sequence.frame_duration(), Duration::from_secs_f64(1.0 / 30.0));
        sequence.accumulator = Duration::ZERO;
        sequence.last_tick = t0;
        sequence.advance_at(t0 + Duration::from_millis(105));
        assert_eq!(sequence.current, 1, "105 ms at 30 FPS advances three frames: 1→2→0→1");

        // Manual frame stepping wraps only while looping is on.
        sequence.previous_frame();
        assert_eq!(sequence.current, 0);
        sequence.previous_frame();
        assert_eq!(sequence.current, 2);
        sequence.next_frame();
        assert_eq!(sequence.current, 0);
        sequence.toggle_looping();
        assert!(!sequence.looping);
        sequence.previous_frame();
        assert_eq!(sequence.current, 0, "non-looping previous stays on first");
        sequence.next_frame();
        sequence.next_frame();
        sequence.next_frame();
        assert_eq!(sequence.current, 2, "non-looping next stops at last");
        sequence.playing = true;
        sequence.accumulator = Duration::ZERO;
        sequence.last_tick = t0;
        sequence.advance_at(t0 + Duration::from_millis(80));
        assert_eq!(sequence.current, 2);
        assert!(!sequence.playing, "non-looping playback stops on last frame");
        sequence.toggle_playing();
        assert!(sequence.playing);
        assert_eq!(sequence.current, 0, "Play on finished one-shot replays from start");

        // Closing drops cached textures and restores the same live grid state.
        session.back_to_gallery();
        assert_eq!(session.screen, Screen::Gallery);
        assert!(session.sequence.is_none());
        assert_eq!(session.siblings.as_ptr(), siblings_ptr);
        assert_eq!(session.selection_len(), 4);
        assert_eq!(session.restore_scroll, Some(egui::Vec2::new(0.0, 88.0)));
        assert!(session.start_sequence(&egui::Context::default()), "selection can launch preview again");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_fps_input_applies_valid_values_immediately_and_keeps_playback_safe() {
        let frames = vec![
            SequenceFrame::Failed("test".to_string()),
            SequenceFrame::Failed("test".to_string()),
        ];
        let mut sequence = ImageSequence::new(
            vec![PathBuf::from("a.png"), PathBuf::from("b.png")],
            frames,
        );
        assert_eq!(SEQUENCE_FPS_OPTIONS, [1, 2, 5, 10, 12, 15, 24, 30], "quick presets stay unchanged");
        assert_eq!(sequence.fps, 12);
        assert_eq!(sequence.fps_input, "12");

        // Every example from the request, entered without an Apply/Enter step.
        for wanted in [8u32, 18, 25, 40] {
            sequence.edit_fps_input(&wanted.to_string());
            assert_eq!(sequence.fps, wanted, "valid typed FPS takes effect immediately");
            assert_eq!(sequence.fps_input, wanted.to_string());
            assert_eq!(sequence.frame_duration(), Duration::from_secs_f64(1.0 / wanted as f64));
        }
        assert!(sequence.playing, "editing the rate does not pause or stop playback");

        // Existing preset API still works and mirrors its value into the box.
        sequence.set_fps(30);
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (30, "30"));

        // Invalid drafts stay editable so a partially typed decimal/negative sign or a
        // mistyped letter does not turn into a different number on the next keystroke.
        // Playback keeps the last valid rate for the whole invalid draft, then restores it.
        for invalid in ["abc", "18.5", "-8", "40 ", "１２", "0x10"] {
            sequence.edit_fps_input(invalid);
            assert_eq!(sequence.fps, 30, "invalid input {invalid:?} must not change FPS");
            assert_eq!(sequence.fps_input, invalid, "the draft remains editable while invalid");
            assert_eq!(sequence.frame_duration(), Duration::from_secs_f64(1.0 / 30.0));
            assert!(sequence.playing, "an invalid draft must not stop playback");
            sequence.finish_fps_input();
            assert_eq!(sequence.fps_input, "30", "leaving the invalid draft restores the active rate");
        }

        // Simulate actual per-keystroke replacement: invalid characters do not get
        // accidentally appended to the old valid number on the following frame.
        sequence.edit_fps_input("-");
        sequence.edit_fps_input("-8");
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (30, "-8"));
        sequence.finish_fps_input();
        sequence.edit_fps_input("1");
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (1, "1"));
        sequence.edit_fps_input("18");
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (18, "18"));
        sequence.edit_fps_input("18.");
        sequence.edit_fps_input("18.5");
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (18, "18.5"));
        sequence.finish_fps_input();
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (18, "18"));
        sequence.set_fps(30);

        // Empty is allowed only while editing: the previous rate stays live, then the box is restored.
        sequence.edit_fps_input("");
        assert_eq!(sequence.fps, 30);
        assert_eq!(sequence.fps_input, "");
        assert_eq!(sequence.frame_duration(), Duration::from_secs_f64(1.0 / 30.0));
        sequence.finish_fps_input();
        assert_eq!(sequence.fps_input, "30");

        // Out-of-range integers saturate to the supported range instead of producing zero/huge timers.
        for (typed, expected) in [
            ("0", 1u32),
            ("000", 1),
            ("1", 1),
            ("08", 8),
            ("240", 240),
            ("241", 240),
            ("999999", 240),
            ("999999999999999999999999999999999999", 240),
        ] {
            sequence.edit_fps_input(typed);
            assert_eq!(sequence.fps, expected, "typed {typed:?} is clamped to the supported range");
            assert_eq!(sequence.fps_input, expected.to_string(), "the box shows the effective value");
        }
        assert_eq!(SEQUENCE_MIN_FPS, 1);
        assert_eq!(SEQUENCE_MAX_FPS, 240);
        assert!(sequence.frame_duration() >= Duration::from_millis(4));

        // Direct callers (including existing preset/tests) are clamped the same way.
        sequence.set_fps(0);
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (1, "1"));
        sequence.set_fps(u32::MAX);
        assert_eq!((sequence.fps, sequence.fps_input.as_str()), (240, "240"));

        // A custom rate really advances the timer at that rate (18 FPS, two frames in 120 ms).
        sequence.set_fps(18);
        sequence.playing = true;
        sequence.current = 0;
        sequence.accumulator = Duration::ZERO;
        let t0 = Instant::now();
        sequence.last_tick = t0;
        sequence.advance_at(t0 + Duration::from_millis(60));
        assert_eq!(sequence.current, 1);
        sequence.advance_at(t0 + Duration::from_millis(120));
        assert_eq!(sequence.current, 0, "looping resumes from the first frame at the custom rate");
        assert!(sequence.playing);
    }
}
