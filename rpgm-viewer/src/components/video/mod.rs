//! In-app video playback for LQA1 movies and ordinary video files.
//!
//! LQA1 payloads are decrypted in memory through the same `asset_io` path as
//! pictures and music.  The open-source FFmpeg executable is embedded inside
//! RPGMViewer.exe at compile time; on first use it is materialized in a
//! per-user runtime cache and invoked without a console window.  FFmpeg emits
//! raw RGBA frames over a pipe, which are uploaded directly to an egui
//! texture.  No plaintext video is ever written to disk.

pub mod ui;

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};
use log::{info, warn};
use regex::Regex;
use rpgm_enc::Decrypter;
use rodio::buffer::SamplesBuffer;
use rodio::{
    ChannelCount, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, source::Source,
};

/// The right-hand viewer is normally about 800 px wide.  Decoding directly at
/// (at most) 960 px wide keeps 60 fps VP9 clips fluid while preserving more
/// than enough detail for the in-app viewport.
const MAX_DECODE_WIDTH: u32 = 960;
/// Bound decoded frames held between the decoder thread and the renderer.
const FRAME_QUEUE: usize = 6;

/// The complete, unmodified FFmpeg 9.0.2 essentials executable is compiled
/// into the viewer's own PE image.  Keeping it as a byte array here is what
/// makes the shipped product a single self-contained RPGMViewer.exe; no DLL
/// or ffmpeg.exe has to accompany it.
const EMBEDDED_FFMPEG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../ffmpeg.exe"));
const EMBEDDED_FFMPEG_ID: &str = "ffmpeg-9.0.2-3256173f";
static FFMPEG_CACHE: OnceLock<Result<PathBuf, String>> = OnceLock::new();

/// Video extensions understood by the player.  LQA1 detection is by magic,
/// not by extension, so `.webm` files may be encrypted or ordinary WebM.
pub fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "webm" | "mp4" | "m4v" | "mov" | "mkv" | "avi"
            )
        })
        .unwrap_or(false)
}

/// Root used for previous/next navigation when a movie is passed directly.
/// A game's `...\www\movies\...` tree is treated as one playlist; ordinary
/// loose videos use their own parent directory.
pub fn playlist_root_for(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if ancestor
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("movies"))
        {
            return ancestor.to_path_buf();
        }
    }
    path.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Collect movies for previous/next navigation: files in the root first,
/// then subdirectories in natural name order.  This is intentionally broader
/// than audio's direct-folder playlist because the game spreads its 213 clips
/// over `lq_cg`, `lq_duo`, `lq_peek`, `lq_walkie` and nested outfit folders.
pub fn collect_video_playlist(root: &Path) -> Vec<PathBuf> {
    fn visit(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files = Vec::new();
        let mut folders = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.is_file() && is_video_path(&path) {
                files.push(path);
            }
        }
        files.sort_by_key(|path| path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()));
        folders.sort_by_key(|path| path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()));
        out.extend(files);
        for folder in folders {
            visit(&folder, out);
        }
    }
    let mut playlist = Vec::new();
    visit(root, &mut playlist);
    playlist
}

/// Start the embedded FFmpeg child process without a console window.
fn ffmpeg_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Return the runtime-cached copy of the FFmpeg executable embedded in this
/// binary. Extraction happens once per build/version in
/// `%LOCALAPPDATA%\RPGMViewer\codec` (or the platform temp directory); later
/// launches and all worker threads reuse that file.
pub fn ffmpeg_executable() -> Result<PathBuf, String> {
    FFMPEG_CACHE
        .get_or_init(materialize_embedded_ffmpeg)
        .clone()
}

fn materialize_embedded_ffmpeg() -> Result<PathBuf, String> {
    let filename = if cfg!(target_os = "windows") {
        format!("{EMBEDDED_FFMPEG_ID}.exe")
    } else {
        EMBEDDED_FFMPEG_ID.to_string()
    };
    let expected_len = EMBEDDED_FFMPEG.len() as u64;

    fn extract_to(cache_dir: &Path, filename: &str, expected_len: u64) -> Result<PathBuf, String> {
        std::fs::create_dir_all(cache_dir).map_err(|err| {
            format!(
                "无法准备内置解码器的缓存目录 {}：{err}",
                cache_dir.display()
            )
        })?;
        let target = cache_dir.join(filename);
        if std::fs::metadata(&target).is_ok_and(|meta| meta.len() == expected_len) {
            return Ok(target);
        }
        let temporary = cache_dir.join(format!(
            "{EMBEDDED_FFMPEG_ID}-{}.tmp",
            std::process::id()
        ));
        let result = (|| -> Result<(), String> {
            std::fs::write(&temporary, EMBEDDED_FFMPEG).map_err(|err| {
                format!(
                    "无法释放内嵌解码器到 {}（需要约 101 MB 可用空间）：{err}",
                    cache_dir.display()
                )
            })?;
            let _ = std::fs::remove_file(&target);
            std::fs::rename(&temporary, &target).map_err(|err| {
                format!("无法完成内嵌解码器初始化 {}：{err}", target.display())
            })
        })();
        if let Err(err) = result {
            let _ = std::fs::remove_file(&temporary);
            return Err(err);
        }
        Ok(target)
    }

    // Prefer a per-user persistent cache.  Restricted desktop sandboxes or
    // policy-managed machines may deny AppData writes, so transparently fall
    // back to TEMP and finally a hidden cache beside the executable.  An
    // explicit override is useful for portable/test launchers.
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::var_os("RPGMVIEWER_CACHE_DIR") {
        candidates.push(PathBuf::from(dir));
    }
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(base).join("RPGMViewer").join("codec"));
    }
    candidates.push(std::env::temp_dir().join("RPGMViewer-codec"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join(".rpgmviewer-codec"));
        }
    }
    let mut errors = Vec::new();
    for candidate in candidates {
        match extract_to(&candidate, &filename, expected_len) {
            Ok(path) => return Ok(path),
            Err(err) => errors.push(err),
        }
    }
    Err(format!(
        "内置 FFmpeg 解码器释放失败（已尝试用户缓存、临时目录和程序目录）：{}",
        errors.join("；")
    ))
}

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: Duration,
    pub has_audio: bool,
    pub video_codec: String,
    #[allow(dead_code)] // retained for diagnostics and asserted by unit tests
    pub audio_codec: Option<String>,
    decode_width: u32,
    decode_height: u32,
}

impl VideoInfo {
    fn scaled(width: u32, height: u32) -> (u32, u32) {
        if width > MAX_DECODE_WIDTH {
            let out_w = MAX_DECODE_WIDTH;
            let out_h = ((height as f64 * out_w as f64 / width as f64).round() as u32).max(2);
            (out_w, out_h)
        } else {
            (width, height)
        }
    }
}

/// Parse the human-readable metadata printed by FFmpeg for an input stream.
fn parse_probe(stderr: &str) -> Result<VideoInfo, String> {
    let input = stderr.split("Output #0").next().unwrap_or(stderr);
    let duration_re = Regex::new(r"Duration:\s*(\d+):(\d+):(\d+(?:\.\d+)?)")
        .map_err(|err| err.to_string())?;
    let dimensions_re = Regex::new(r"\b(\d{2,5})x(\d{2,5})\b").map_err(|err| err.to_string())?;
    let fps_re = Regex::new(r"([0-9]+(?:\.[0-9]+)?) fps").map_err(|err| err.to_string())?;

    let duration_caps = duration_re
        .captures(input)
        .ok_or_else(|| "FFmpeg 未能读出视频时长".to_string())?;
    let hours: u64 = duration_caps[1].parse().unwrap_or(0);
    let minutes: u64 = duration_caps[2].parse().unwrap_or(0);
    let seconds: f64 = duration_caps[3].parse().unwrap_or(0.0);
    let duration = Duration::from_secs_f64(
        (hours * 3600 + minutes * 60) as f64 + seconds,
    );
    if duration.is_zero() {
        return Err("视频时长为 0".to_string());
    }

    let mut width = None;
    let mut height = None;
    let mut fps = None;
    let mut has_audio = false;
    let mut video_codec = String::new();
    let mut audio_codec = None;

    for raw in input.lines() {
        let line = raw.trim_start();
        if !line.starts_with("Stream #0:") {
            continue;
        }
        if let Some(pos) = line.find("Video: ") {
            if width.is_none() {
                let rest = &line[pos + "Video: ".len()..];
                video_codec = rest
                    .split(|ch: char| ch.is_whitespace() || ch == ',')
                    .next()
                    .unwrap_or("video")
                    .to_string();
                if let Some(caps) = dimensions_re.captures(rest) {
                    width = caps[1].parse::<u32>().ok();
                    height = caps[2].parse::<u32>().ok();
                }
                fps = fps_re
                    .captures(rest)
                    .and_then(|caps| caps[1].parse::<f64>().ok());
            }
        } else if let Some(pos) = line.find("Audio: ") {
            has_audio = true;
            if audio_codec.is_none() {
                audio_codec = Some(
                    line[pos + "Audio: ".len()..]
                        .split(|ch: char| ch.is_whitespace() || ch == ',')
                        .next()
                        .unwrap_or("audio")
                        .to_string(),
                );
            }
        }
    }

    let width = width.ok_or_else(|| "FFmpeg 未能读出视频分辨率".to_string())?;
    let height = height.ok_or_else(|| "FFmpeg 未能读出视频分辨率".to_string())?;
    let fps = fps.ok_or_else(|| "FFmpeg 未能读出视频帧率".to_string())?;
    if width == 0 || height == 0 || !fps.is_finite() || fps <= 0.0 {
        return Err("FFmpeg 返回了无效的视频参数".to_string());
    }
    let (decode_width, decode_height) = VideoInfo::scaled(width, height);
    Ok(VideoInfo {
        width,
        height,
        fps,
        duration,
        has_audio,
        video_codec,
        audio_codec,
        decode_width,
        decode_height,
    })
}

fn write_stdin(mut stdin: std::process::ChildStdin, bytes: Arc<Vec<u8>>) {
    // The probing/decoding process may finish before consuming all input.
    // A closed pipe is expected in that case and is deliberately ignored.
    let _ = stdin.write_all(bytes.as_slice());
    let _ = stdin.flush();
}

fn probe_video(ffmpeg: &Path, plain: Arc<Vec<u8>>) -> Result<VideoInfo, String> {
    let mut command = ffmpeg_command(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-nostdin",
            "-i",
            "pipe:0",
            "-t",
            "0",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|err| format!("无法启动 FFmpeg 探测视频信息：{err}"))?;
    let stdin = child.stdin.take().ok_or("无法连接 FFmpeg 输入")?;
    let output = std::thread::scope(|scope| {
        scope.spawn(move || write_stdin(stdin, plain));
        child.wait_with_output()
    })
    .map_err(|err| format!("读取 FFmpeg 输出失败：{err}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    parse_probe(&stderr).map_err(|err| {
        let tail: String = stderr.chars().rev().take(500).collect::<String>().chars().rev().collect();
        format!("{err}（FFmpeg：{}）", tail.trim().replace(['\r', '\n'], " "))
    })
}

/// Decode the audio track through FFmpeg to stereo 48 kHz float PCM.  Only
/// two clips in the bundled game contain audio, so keeping the short PCM in
/// memory allows instant, sample-accurate restart when the user seeks.
fn decode_audio_buffer(
    ffmpeg: &Path,
    plain: Arc<Vec<u8>>,
) -> Result<SamplesBuffer, String> {
    let mut command = ffmpeg_command(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-i",
            "pipe:0",
            "-map",
            "0:a:0",
            "-vn",
            "-sn",
            "-dn",
            "-ac",
            "2",
            "-ar",
            "48000",
            "-f",
            "f32le",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|err| format!("无法启动 FFmpeg 音频解码：{err}"))?;
    let stdin = child.stdin.take().ok_or("无法连接 FFmpeg 音频输入")?;
    let output = std::thread::scope(|scope| {
        scope.spawn(move || write_stdin(stdin, plain));
        child.wait_with_output()
    })
    .map_err(|err| format!("读取 FFmpeg 音频失败：{err}"))?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(format!(
            "FFmpeg 音频解码失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() % 4 != 0 {
        return Err("FFmpeg 返回了不完整的 PCM 数据".to_string());
    }
    let mut samples = Vec::with_capacity(output.stdout.len() / 4);
    for chunk in output.stdout.chunks_exact(4) {
        samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    let channels = ChannelCount::new(2).ok_or("无效声道数")?;
    let rate = SampleRate::new(48_000).ok_or("无效采样率")?;
    Ok(SamplesBuffer::new(channels, rate, samples))
}

/// Decode one representative RGBA frame for a gallery thumbnail.  This runs
/// on the gallery's existing background thumbnail worker, uses the same
/// in-memory LQA1 decryption and embedded FFmpeg, and never writes plaintext.
/// A seek a little into the clip avoids the black fade-in at frame zero.
pub fn video_thumbnail(
    path: &Path,
    max_width: u32,
    max_height: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let raw = std::fs::read(path).map_err(|err| format!("读取失败：{err}"))?;
    let plain = crate::components::asset_io::decode_media_bytes(path, raw, None)?;
    let plain = Arc::new(plain);
    let ffmpeg = ffmpeg_executable()?;
    let info = probe_video(&ffmpeg, plain.clone())?;
    let scale = (max_width as f64 / info.width as f64)
        .min(max_height as f64 / info.height as f64)
        .min(1.0);
    let out_w = ((info.width as f64 * scale).round() as u32).max(2);
    let out_h = ((info.height as f64 * scale).round() as u32).max(2);
    // Midpoint: past any fade-from-black and before the fade-out that closes
    // many of the game's short clips, so the gallery tile shows real content.
    let preview_at = info.duration.mul_f64(0.5);

    let mut command = ffmpeg_command(&ffmpeg);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i", "pipe:0"]);
    if preview_at > Duration::ZERO {
        command.arg("-ss").arg(format!("{:.6}", preview_at.as_secs_f64()));
    }
    command.args([
        "-map",
        "0:v:0",
        "-an",
        "-sn",
        "-dn",
        "-frames:v",
        "1",
        "-vf",
        &format!("scale={out_w}:{out_h}:flags=lanczos"),
        "-pix_fmt",
        "rgba",
        "-f",
        "rawvideo",
        "pipe:1",
    ]);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|err| format!("无法启动内嵌 FFmpeg 生成缩略图：{err}"))?;
    let stdin = child.stdin.take().ok_or("无法连接 FFmpeg 缩略图输入")?;
    let output = std::thread::scope(|scope| {
        scope.spawn(move || write_stdin(stdin, plain));
        child.wait_with_output()
    })
    .map_err(|err| format!("读取 FFmpeg 缩略图失败：{err}"))?;
    let expected = out_w as usize * out_h as usize * 4;
    if !output.status.success() || output.stdout.len() != expected {
        return Err(format!(
            "FFmpeg 视频缩略图失败（{} 字节 / 期望 {expected}）：{}",
            output.stdout.len(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok((out_w, out_h, output.stdout))
}

struct VideoAudio {
    sink: MixerDeviceSink,
    player: Option<Player>,
    buffer: SamplesBuffer,
    volume: f32,
}

impl VideoAudio {
    fn new(buffer: SamplesBuffer, volume: f32) -> Result<Self, String> {
        let mut sink = DeviceSinkBuilder::open_default_sink()
            .map_err(|err| format!("没有可用的音频输出设备：{err}"))?;
        sink.log_on_drop(false);
        Ok(Self {
            sink,
            player: None,
            buffer,
            volume,
        })
    }

    fn start(&mut self, at: Duration) {
        self.stop();
        let player = Player::connect_new(self.sink.mixer());
        player.set_volume(self.volume);
        player.append(self.buffer.clone().skip_duration(at));
        player.play();
        self.player = Some(player);
    }

    fn stop(&mut self) {
        if let Some(player) = self.player.take() {
            player.clear();
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(player) = &self.player {
            player.set_volume(self.volume);
        }
    }
}

struct VideoFrame {
    index: u64,
    pixels: Vec<u8>,
}

enum FrameEvent {
    Frame(VideoFrame),
    Done(Option<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaybackPhase {
    Playing,
    Paused,
    Ended,
}

struct VideoSession {
    path: PathBuf,
    info: VideoInfo,
    ffmpeg: PathBuf,
    plain: Arc<Vec<u8>>,
    audio: Option<VideoAudio>,
    audio_note: Option<String>,
    texture: Option<TextureHandle>,
    frames: VecDeque<VideoFrame>,
    rx: Option<Receiver<FrameEvent>>,
    child: Option<Child>,
    phase: PlaybackPhase,
    /// Position at which the current clock/decoder was started.
    base: Duration,
    /// Wall-clock anchor while playing.  `None` means buffering or paused.
    anchor: Option<Instant>,
    /// The container timestamp fed to FFmpeg's input seek; frame indexes from
    /// FFmpeg restart at zero relative to this point.
    decode_start: Duration,
    have_new_frame: bool,
    decoder_finished: bool,
    error: Option<String>,
    scrubbing: Option<Duration>,
}

impl Drop for VideoSession {
    fn drop(&mut self) {
        self.rx = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl VideoSession {
    fn open(
        path: &Path,
        ctx: &egui::Context,
        decrypter: Option<&Decrypter>,
        volume: f32,
    ) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|err| format!("无法读取文件：{err}"))?;
        let plain = crate::components::asset_io::decode_media_bytes(path, raw, decrypter)?;
        let plain = Arc::new(plain);
        let ffmpeg = ffmpeg_executable()?;
        let info = probe_video(&ffmpeg, plain.clone())?;

        let mut audio = None;
        let mut audio_note = None;
        if info.has_audio {
            match decode_audio_buffer(&ffmpeg, plain.clone()) {
                Ok(buffer) => match VideoAudio::new(buffer, volume) {
                    Ok(a) => audio = Some(a),
                    Err(err) => {
                        warn!("Video audio output unavailable: {err}");
                        audio_note = Some(err);
                    }
                },
                Err(err) => {
                    warn!("Video audio decode failed: {err}");
                    audio_note = Some(err);
                }
            }
        }

        let mut session = Self {
            path: path.to_path_buf(),
            info,
            ffmpeg,
            plain,
            audio,
            audio_note,
            texture: None,
            frames: VecDeque::new(),
            rx: None,
            child: None,
            phase: PlaybackPhase::Playing,
            base: Duration::ZERO,
            anchor: None,
            decode_start: Duration::ZERO,
            have_new_frame: false,
            decoder_finished: false,
            error: None,
            scrubbing: None,
        };
        session.start_decoder(Duration::ZERO)?;
        info!(
            "Opened video {:?}: {}x{} -> {}x{}, {:.3} fps, {:.2}s, {}, audio={}",
            path,
            session.info.width,
            session.info.height,
            session.info.decode_width,
            session.info.decode_height,
            session.info.fps,
            session.info.duration.as_secs_f64(),
            session.info.video_codec,
            session.info.has_audio
        );
        let _ = ctx; // texture is created lazily when the first frame arrives
        Ok(session)
    }

    fn start_decoder(&mut self, from: Duration) -> Result<(), String> {
        self.rx = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.frames.clear();
        self.decode_start = from;
        self.have_new_frame = false;
        self.decoder_finished = false;
        self.error = None;

        let mut command = ffmpeg_command(&self.ffmpeg);
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        // Input seeking cannot be used here: stdin is a non-seekable pipe and
        // FFmpeg's demuxer may skip to a guessed byte offset, producing
        // corrupt frames or zero frames near the end of a WebM clip.  Seeking
        // after `-i` is output-side, decodes/discards from frame zero and is
        // frame-accurate for every seek position (including the short tail).
        command.args(["-i", "pipe:0"]);
        if from > Duration::ZERO {
            command.arg("-ss").arg(format!("{:.6}", from.as_secs_f64()));
        }
        command.args(["-map", "0:v:0", "-an", "-sn", "-dn"]);
        if self.info.decode_width != self.info.width || self.info.decode_height != self.info.height {
            command.arg("-vf").arg(format!(
                "scale={}:{}:flags=lanczos",
                self.info.decode_width, self.info.decode_height
            ));
        }
        command.args([
            "-fps_mode",
            "cfr",
            "-r",
            &format!("{:.6}", self.info.fps),
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|err| format!("无法启动 FFmpeg 视频解码：{err}"))?;
        let stdin = child.stdin.take().ok_or("无法连接 FFmpeg 输入")?;
        let mut stdout = child.stdout.take().ok_or("无法连接 FFmpeg 输出")?;
        let mut stderr = child.stderr.take().ok_or("无法连接 FFmpeg 错误输出")?;

        let plain = self.plain.clone();
        std::thread::spawn(move || write_stdin(stdin, plain));

        let (tx, rx): (SyncSender<FrameEvent>, Receiver<FrameEvent>) = mpsc::sync_channel(FRAME_QUEUE);
        let frame_bytes = self.info.decode_width as usize * self.info.decode_height as usize * 4;
        std::thread::spawn(move || {
            let mut index = 0u64;
            loop {
                let mut pixels = vec![0u8; frame_bytes];
                match stdout.read_exact(&mut pixels) {
                    Ok(()) => {
                        if tx
                            .send(FrameEvent::Frame(VideoFrame { index, pixels }))
                            .is_err()
                        {
                            return;
                        }
                        index += 1;
                    }
                    Err(err) => {
                        let mut message = String::new();
                        let _ = stderr.read_to_string(&mut message);
                        let error = if index == 0 && !message.trim().is_empty() {
                            Some(message.trim().to_string())
                        } else if index == 0 && err.kind() != std::io::ErrorKind::UnexpectedEof {
                            Some(err.to_string())
                        } else {
                            None
                        };
                        let _ = tx.send(FrameEvent::Done(error));
                        return;
                    }
                }
            }
        });

        self.child = Some(child);
        self.rx = Some(rx);
        Ok(())
    }

    fn position(&self) -> Duration {
        if let Some(scrub) = self.scrubbing {
            return scrub.min(self.info.duration);
        }
        match (self.phase, self.anchor) {
            (PlaybackPhase::Playing, Some(anchor)) => self
                .base
                .saturating_add(anchor.elapsed())
                .min(self.info.duration),
            _ => self.base.min(self.info.duration),
        }
    }

    fn start_clock(&mut self) {
        self.anchor = Some(Instant::now());
        if let Some(audio) = &mut self.audio {
            audio.start(self.base);
        }
    }

    fn update(&mut self, ctx: &egui::Context) {
        // Keep a tight bound on decoded frames owned by this session.  The
        // channel itself already provides back-pressure, so only take as many
        // events as the local look-ahead queue has room for; draining the
        // channel in a tight loop would defeat it and buffer the whole clip
        // (hundreds of megabytes of raw RGBA) while paused or on a slow GPU.
        const MAX_LOOKAHEAD: usize = FRAME_QUEUE + 2;
        let mut events = Vec::new();
        let mut disconnected = false;
        let room = MAX_LOOKAHEAD.saturating_sub(self.frames.len());
        if let Some(rx) = &self.rx {
            for _ in 0..room {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.rx = None;
        }

        for event in events {
            match event {
                FrameEvent::Frame(frame) => {
                    self.have_new_frame = true;
                    self.frames.push_back(frame);
                }
                FrameEvent::Done(error) => {
                    self.decoder_finished = true;
                    self.rx = None;
                    if let Some(mut child) = self.child.take() {
                        let _ = child.wait();
                    }
                    if let Some(error) = error {
                        warn!("FFmpeg stopped without producing a frame: {error}");
                        self.error = Some(format!("开源解码器无法解码这个视频：{error}"));
                        self.anchor = None;
                    }
                }
            }
        }

        // Pick the newest decoded frame whose timestamp is not in the future.
        // Frames ahead of the clock stay queued; the bounded channel then
        // back-pressures FFmpeg so it only stays a few frames ahead.
        let position = self.position();
        let relative = position.saturating_sub(self.decode_start);
        let target_index = (relative.as_secs_f64() * self.info.fps).floor() as u64;
        let mut newest_due = None;
        while let Some(front) = self.frames.front() {
            if front.index <= target_index {
                newest_due = self.frames.pop_front();
            } else {
                break;
            }
        }
        if let Some(frame) = newest_due {
            let expected = self.info.decode_width as usize * self.info.decode_height as usize * 4;
            if frame.pixels.len() != expected {
                self.error = Some("解码器返回了尺寸不匹配的帧".to_string());
                self.phase = PlaybackPhase::Paused;
                self.anchor = None;
            } else {
                let image = ColorImage::from_rgba_unmultiplied(
                    [
                        self.info.decode_width as usize,
                        self.info.decode_height as usize,
                    ],
                    &frame.pixels,
                );
                if let Some(texture) = &mut self.texture {
                    texture.set(image, TextureOptions::LINEAR);
                } else {
                    self.texture = Some(ctx.load_texture(
                        format!("video-frame-{}", self.path.display()),
                        image,
                        TextureOptions::LINEAR,
                    ));
                }
            }
        }

        if self.phase == PlaybackPhase::Playing
            && self.anchor.is_none()
            && self.have_new_frame
            && self.error.is_none()
        {
            self.start_clock();
        }

        if self.phase == PlaybackPhase::Playing && self.position() >= self.info.duration {
            self.base = self.info.duration;
            self.anchor = None;
            self.phase = PlaybackPhase::Ended;
            self.scrubbing = None;
            if let Some(audio) = &mut self.audio {
                audio.stop();
            }
        }

        if self.phase == PlaybackPhase::Playing {
            ctx.request_repaint_after(Duration::from_millis(15));
        } else if self.rx.is_some() && !self.have_new_frame {
            // Keep painting the spinner until the first frame arrives, also
            // when paused immediately after a seek.
            ctx.request_repaint_after(Duration::from_millis(30));
        } else if self.phase == PlaybackPhase::Paused && !self.frames.is_empty() {
            // The worker may have just filled the queue; one more pass lets
            // the paused image show the exact newly sought frame.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn pause(&mut self) {
        if self.phase != PlaybackPhase::Playing {
            return;
        }
        self.base = self.position();
        self.anchor = None;
        self.phase = PlaybackPhase::Paused;
        self.scrubbing = None;
        if let Some(audio) = &mut self.audio {
            audio.stop();
        }
    }

    fn play(&mut self) {
        match self.phase {
            PlaybackPhase::Playing => {}
            PlaybackPhase::Paused => {
                self.phase = PlaybackPhase::Playing;
                self.scrubbing = None;
                if self.have_new_frame && self.error.is_none() {
                    self.start_clock();
                }
            }
            PlaybackPhase::Ended => self.seek_to(Duration::ZERO, true),
        }
    }

    fn toggle_play(&mut self) {
        match self.phase {
            PlaybackPhase::Playing => self.pause(),
            PlaybackPhase::Paused | PlaybackPhase::Ended => self.play(),
        }
    }

    fn seek_to(&mut self, target: Duration, play: bool) {
        let target = target.min(self.info.duration);
        self.scrubbing = None;
        self.anchor = None;
        if let Some(audio) = &mut self.audio {
            audio.stop();
        }
        if target >= self.info.duration {
            self.base = self.info.duration;
            self.phase = PlaybackPhase::Ended;
            return;
        }
        self.base = target;
        self.phase = if play {
            PlaybackPhase::Playing
        } else {
            PlaybackPhase::Paused
        };
        if let Err(err) = self.start_decoder(target) {
            self.error = Some(err);
            self.phase = PlaybackPhase::Paused;
        }
    }

    fn seek_relative(&mut self, seconds: f32) {
        let was_playing = self.phase == PlaybackPhase::Playing;
        let current = self.position();
        let target_secs = (current.as_secs_f64() + seconds as f64).max(0.0);
        self.seek_to(Duration::from_secs_f64(target_secs), was_playing);
    }

    fn set_volume(&mut self, volume: f32) {
        if let Some(audio) = &mut self.audio {
            audio.set_volume(volume);
        }
    }

}

/// State owned by the main application.  Kept out of serde persistence: video
/// is transient playback state, not part of the remembered folder settings.
pub struct VideoState {
    session: Option<VideoSession>,
    pub(crate) volume: f32,
    pub(crate) muted: bool,
    fullscreen: bool,
    last_error: Option<(PathBuf, String)>,
    playlist: Vec<PathBuf>,
    playlist_index: usize,
}

impl Default for VideoState {
    fn default() -> Self {
        Self {
            session: None,
            volume: 1.0,
            muted: false,
            fullscreen: false,
            last_error: None,
            playlist: Vec::new(),
            playlist_index: 0,
        }
    }
}

impl VideoState {
    pub fn effective_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }

    pub fn is_active(&self) -> bool {
        self.session.is_some() || self.last_error.is_some()
    }

    #[allow(dead_code)] // used by the real-asset control QA and handy for diagnostics
    pub fn is_playing(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.phase == PlaybackPhase::Playing)
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    /// Path currently selected in the explicit (gallery) play list.  The
    /// independent media viewer uses this to follow next/previous controls.
    pub fn current_path(&self) -> Option<&Path> {
        self.playlist
            .get(self.playlist_index)
            .filter(|_| self.session.is_some() || self.last_error.is_some())
            .map(PathBuf::as_path)
    }

    /// Open a movie in the right-hand viewer.  LQA1 is authenticated and
    /// decrypted in memory before FFmpeg sees any bytes.
    pub fn open(
        &mut self,
        path: &Path,
        ctx: &egui::Context,
        decrypter: Option<&Decrypter>,
    ) -> Result<(), String> {
        let root = playlist_root_for(path);
        let playlist = collect_video_playlist(&root);
        self.open_in_playlist(path, playlist, ctx, decrypter)
    }

    /// Open `path` using an explicit previous/next list.  The gallery passes
    /// its recursive movie list, while ordinary folder playback passes the
    /// movies below the currently opened directory.
    pub fn open_in_playlist(
        &mut self,
        path: &Path,
        mut playlist: Vec<PathBuf>,
        ctx: &egui::Context,
        decrypter: Option<&Decrypter>,
    ) -> Result<(), String> {
        let mut index = playlist.iter().position(|candidate| candidate == path);
        if index.is_none() {
            let canonical = std::fs::canonicalize(path).ok();
            index = playlist.iter().position(|candidate| {
                canonical.is_some() && std::fs::canonicalize(candidate).ok() == canonical
            });
        }
        let index = match index {
            Some(index) => index,
            None => {
                playlist.insert(0, path.to_path_buf());
                0
            }
        };
        self.playlist = playlist;
        self.playlist_index = index;
        self.session = None;
        self.last_error = None;
        match VideoSession::open(path, ctx, decrypter, self.effective_volume()) {
            Ok(session) => {
                self.session = Some(session);
                Ok(())
            }
            Err(err) => {
                warn!("Unable to open video {}: {err}", path.display());
                self.last_error = Some((path.to_path_buf(), err.clone()));
                Err(err)
            }
        }
    }

    fn play_relative(
        &mut self,
        delta: isize,
        ctx: &egui::Context,
        decrypter: Option<&Decrypter>,
    ) -> Result<(), String> {
        if self.playlist.len() <= 1 {
            return Ok(());
        }
        let len = self.playlist.len() as isize;
        let next = (self.playlist_index as isize + delta).rem_euclid(len) as usize;
        let path = self.playlist[next].clone();
        let playlist = std::mem::take(&mut self.playlist);
        self.open_in_playlist(&path, playlist, ctx, decrypter)
    }

    pub fn close(&mut self, ctx: &egui::Context) {
        self.session = None;
        self.last_error = None;
        self.playlist.clear();
        self.playlist_index = 0;
        self.set_fullscreen(false, ctx);
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool, ctx: &egui::Context) {
        if self.fullscreen != fullscreen {
            self.fullscreen = fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
        }
    }

    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let next = !self.fullscreen;
        self.set_fullscreen(next, ctx);
    }

    pub fn toggle_play(&mut self, ctx: &egui::Context) {
        if let Some(session) = &mut self.session {
            session.toggle_play();
            ctx.request_repaint();
        }
    }

    pub fn seek_relative(&mut self, seconds: f32, ctx: &egui::Context) {
        if let Some(session) = &mut self.session {
            session.seek_relative(seconds);
            ctx.request_repaint();
        }
    }

    pub fn toggle_mute(&mut self) {
        if self.muted || self.volume <= 0.001 {
            self.muted = false;
            if self.volume <= 0.001 {
                self.volume = 0.6;
            }
        } else {
            self.muted = true;
        }
        self.apply_volume();
    }

    pub fn set_volume(&mut self, value: f32) {
        self.volume = value.clamp(0.0, 1.0);
        self.muted = false;
        self.apply_volume();
    }

    fn apply_volume(&mut self) {
        let effective = self.effective_volume();
        if let Some(session) = &mut self.session {
            session.set_volume(effective);
        }
    }

    /// Global shortcuts, active only while the video pane is open and no text
    /// field is consuming keyboard input.
    pub fn handle_shortcuts(&mut self, ctx: &egui::Context, decrypter: Option<&Decrypter>) {
        if !self.is_active() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (space, left, right, mute, fullscreen, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Space),
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
                input.key_pressed(egui::Key::M),
                input.key_pressed(egui::Key::F11),
                input.key_pressed(egui::Key::Escape),
            )
        });
        if escape {
            if self.fullscreen {
                self.set_fullscreen(false, ctx);
            } else {
                self.close(ctx);
            }
            return;
        }
        if self.session.is_none() {
            return;
        }
        if space {
            self.toggle_play(ctx);
        }
        if left {
            let _ = self.play_relative(-1, ctx, decrypter);
        }
        if right {
            let _ = self.play_relative(1, ctx, decrypter);
        }
        if mute {
            self.toggle_mute();
        }
        if fullscreen {
            self.toggle_fullscreen(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_video_extensions_without_touching_images_or_audio() {
        assert!(is_video_path(Path::new(r"C:\game\www\movies\lq_cg\clip.WEBM")));
        assert!(is_video_path(Path::new("movie.mp4")));
        assert!(!is_video_path(Path::new("000.png")));
        assert!(!is_video_path(Path::new("theme.ogg")));
        assert!(!is_video_path(Path::new("notes.txt")));
    }

    #[test]
    fn parses_real_ffmpeg_metadata_shapes() {
        let sample = "\
Input #0, matroska,webm, from 'pipe:0':
  Metadata:
    ENCODER         : Lavf60.16.100
  Duration: 00:00:12.68, start: 0.000000, bitrate: N/A
  Stream #0:0: Video: vp9 (Profile 0), yuv420p(tv, progressive), 1600x900, SAR 1:1 DAR 16:9, 60 fps, 60 tbr, 1k tbn (default)
  Stream #0:1: Audio: opus, 48000 Hz, stereo, fltp
Output #0, null, to 'pipe:':
  Stream #0:0: Video: wrapped_avframe, yuv420p, 1600x900, q=2-31, 60 fps
";
        let info = parse_probe(sample).unwrap();
        assert_eq!((info.width, info.height), (1600, 900));
        assert_eq!((info.decode_width, info.decode_height), (960, 540));
        assert_eq!(info.fps, 60.0);
        assert_eq!(info.duration, Duration::from_millis(12_680));
        assert!(info.has_audio);
        assert_eq!(info.video_codec, "vp9");
        assert_eq!(info.audio_codec.as_deref(), Some("opus"));
    }

    #[test]
    fn keeps_small_video_dimensions_and_parses_fractional_fps() {
        let sample = "\
Input #0, matroska,webm, from 'pipe:0':
  Duration: 00:00:07.92, start: 0.000000, bitrate: N/A
  Stream #0:0: Video: vp8, yuv420p(tv, progressive), 899x631, SAR 1:1 DAR 899:631, 18.95 fps, 18.95 tbr, 1k tbn
";
        let info = parse_probe(sample).unwrap();
        assert_eq!((info.width, info.height), (899, 631));
        assert_eq!((info.decode_width, info.decode_height), (899, 631));
        assert!((info.fps - 18.95).abs() < 1e-9);
        assert!(!info.has_audio);
    }

    #[test]
    fn reports_invalid_probe_data_as_an_error() {
        assert!(parse_probe("FFmpeg failed: Invalid data found").is_err());
        assert!(parse_probe("Duration: 00:00:00.00\nStream #0:0: Video: vp8, 100x100, 30 fps").is_err());
    }

    #[test]
    fn movie_playlist_is_recursive_with_root_files_first() {
        let dir = std::env::temp_dir().join(format!("rpgm-video-playlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lq_cg")).unwrap();
        std::fs::create_dir_all(dir.join("lq_walkie").join("open")).unwrap();
        for rel in [
            "LQ_Root.webm",
            "notes.txt",
            "lq_cg/b.webm",
            "lq_cg/a.webm",
            "lq_cg/cover.png",
            "lq_walkie/open/clip.WEBM",
            "lq_walkie/open/readme.md",
        ] {
            std::fs::write(dir.join(rel), b"placeholder").unwrap();
        }
        let list = collect_video_playlist(&dir);
        let rel: Vec<String> = list
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(
            rel,
            vec![
                "LQ_Root.webm",
                "lq_cg/a.webm",
                "lq_cg/b.webm",
                "lq_walkie/open/clip.WEBM"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn pump(state: &mut VideoState, ctx: &egui::Context, duration: Duration) {
        let end = Instant::now() + duration;
        loop {
            if let Some(session) = &mut state.session {
                session.update(ctx);
            }
            if Instant::now() >= end {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// Opt-in end-to-end check against a real encrypted WebM fixture.  Set
    /// `RPGMVIEWER_TEST_VIDEO` to the fixture path before running ignored tests.
    #[test]
    #[ignore = "requires an opt-in encrypted WebM fixture and bundled FFmpeg"]
    fn real_lqa1_video_controls_pause_seek_replay_volume() {
        let path = PathBuf::from(
            std::env::var("RPGMVIEWER_TEST_VIDEO")
                .expect("set RPGMVIEWER_TEST_VIDEO to an encrypted WebM fixture"),
        );
        assert!(path.is_file(), "encrypted video fixture is not present");
        let ctx = egui::Context::default();
        let mut state = VideoState::default();
        state.open(&path, &ctx, None).expect("authenticated LQ1 WebM opens");
        {
            let session = state.session.as_ref().unwrap();
            assert_eq!((session.info.width, session.info.height), (1600, 900));
            assert_eq!((session.info.decode_width, session.info.decode_height), (960, 540));
            assert_eq!(session.info.fps, 60.0);
            assert!(session.info.has_audio);
            assert_eq!(session.info.video_codec, "vp9");
        }

        // First frame creates the texture and starts the wall clock.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            pump(&mut state, &ctx, Duration::from_millis(10));
            if state
                .session
                .as_ref()
                .is_some_and(|session| session.texture.is_some() && session.anchor.is_some())
            {
                break;
            }
        }
        assert!(state.session.as_ref().unwrap().texture.is_some(), "first frame reached the renderer");
        assert!(state.is_playing());
        pump(&mut state, &ctx, Duration::from_millis(420));
        let playing = state.session.as_ref().unwrap().position();
        assert!(playing > Duration::from_millis(250) && playing < Duration::from_secs(1), "clock should advance in real time, got {playing:?}");

        // Pause freezes the clock and stops the audio player.
        state.toggle_play(&ctx);
        assert!(!state.is_playing());
        let paused = state.session.as_ref().unwrap().position();
        pump(&mut state, &ctx, Duration::from_millis(320));
        let still_paused = state.session.as_ref().unwrap().position();
        assert_eq!(paused, still_paused, "paused time must not advance");
        assert!(state.session.as_ref().unwrap().audio.as_ref().is_some_and(|a| a.player.is_none()));

        // Resume continues from the same position.
        state.toggle_play(&ctx);
        pump(&mut state, &ctx, Duration::from_millis(500));
        let resumed = state.session.as_ref().unwrap().position();
        assert!(resumed >= paused + Duration::from_millis(280), "resume should continue from {paused:?}, got {resumed:?}");
        assert!(resumed < paused + Duration::from_millis(800));

        // Forward seek while playing restarts FFmpeg at the target and starts a fresh clock.
        let before_seek = resumed;
        state.seek_relative(5.0, &ctx);
        let target = before_seek + Duration::from_secs(5);
        {
            let session = state.session.as_ref().unwrap();
            assert!(session.anchor.is_none(), "clock waits for the first frame after seek");
            let error = if session.base >= target {
                session.base - target
            } else {
                target - session.base
            };
            assert!(error < Duration::from_micros(2), "seek target rounding: base={:?}, target={:?}", session.base, target);
            assert!(session.frames.is_empty());
        }
        // Output-side seeking decodes/discards from the start of the clip, so
        // the new clock starts when the first post-seek frame actually arrives.
        let seek_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < seek_deadline
            && state.session.as_ref().unwrap().anchor.is_none()
        {
            pump(&mut state, &ctx, Duration::from_millis(16));
        }
        assert!(state.session.as_ref().unwrap().anchor.is_some(), "post-seek first frame timed out");
        pump(&mut state, &ctx, Duration::from_millis(480));
        let after_seek = state.session.as_ref().unwrap().position();
        assert!(
            after_seek >= target + Duration::from_millis(250) && after_seek < target + Duration::from_secs(1),
            "after seek {after_seek:?} should be just above target {target:?}"
        );

        // Paused seek moves the picture but stays paused.
        state.toggle_play(&ctx);
        let paused_again = state.session.as_ref().unwrap().position();
        state.seek_relative(-3.0, &ctx);
        let paused_target = paused_again - Duration::from_secs(3);
        pump(&mut state, &ctx, Duration::from_millis(350));
        assert!(!state.is_playing());
        let paused_error = {
            let actual = state.session.as_ref().unwrap().position();
            if actual >= paused_target { actual - paused_target } else { paused_target - actual }
        };
        assert!(paused_error < Duration::from_micros(2), "paused seek should land at {paused_target:?}");
        assert!(state.session.as_ref().unwrap().have_new_frame, "paused seek should still decode its first frame");

        // Volume changes reach the video audio player, and mute is reversible.
        state.set_volume(0.25);
        assert!((state.effective_volume() - 0.25).abs() < 1e-6);
        if let Some(audio) = &state.session.as_ref().unwrap().audio {
            assert!((audio.volume - 0.25).abs() < 1e-6);
        }
        state.toggle_mute();
        assert!(state.muted && state.effective_volume() == 0.0);
        if let Some(audio) = &state.session.as_ref().unwrap().audio {
            assert_eq!(audio.volume, 0.0);
        }
        state.toggle_mute();
        assert!(!state.muted && (state.effective_volume() - 0.25).abs() < 1e-6);

        // Near the end, the player enters Ended; pressing play restarts at zero.
        let duration = state.session.as_ref().unwrap().info.duration;
        state.session.as_mut().unwrap().seek_to(duration - Duration::from_millis(260), true);
        let end_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end_deadline
            && state.session.as_ref().unwrap().phase != PlaybackPhase::Ended
        {
            pump(&mut state, &ctx, Duration::from_millis(20));
        }
        {
            let session = state.session.as_ref().unwrap();
            assert_eq!(
                session.phase,
                PlaybackPhase::Ended,
                "short tail reaches Ended (position={:?}, base={:?}, queued={}, have_frame={}, error={:?})",
                session.position(),
                session.base,
                session.frames.len(),
                session.have_new_frame,
                session.error
            );
            assert_eq!(session.position(), duration);
            assert!(session.anchor.is_none());
        }
        state.toggle_play(&ctx);
        pump(&mut state, &ctx, Duration::from_millis(600));
        let replayed = state.session.as_ref().unwrap().position();
        assert!(state.is_playing());
        assert!(replayed > Duration::from_millis(200) && replayed < Duration::from_secs(1), "replay restarted at zero, got {replayed:?}");

        state.close(&ctx);
        assert!(!state.is_active());
        assert!(state.session.is_none());
    }

    #[test]
    #[ignore = "requires opt-in encrypted media fixtures and the embedded FFmpeg executable"]
    fn real_lqa1_previous_next_gallery_and_thumbnail() {
        let root = PathBuf::from(
            std::env::var("RPGMVIEWER_TEST_MOVIES")
                .expect("set RPGMVIEWER_TEST_MOVIES to an encrypted movies fixture directory"),
        );
        let first = root.join("LQ_Liftoff.webm");
        assert!(first.is_file(), "encrypted movies fixture is not present");

        // Music tiles now come from every audio subfolder (bgm/Bgms/bgs/me/se).
        let audio_root = root.parent().unwrap().join("audio");
        let audio_gallery = crate::components::viewer::ViewerSession::from_folder(audio_root);
        assert_eq!(audio_gallery.siblings.len(), 1122, "all encrypted audio appears in the grid");
        assert!(audio_gallery.siblings.iter().all(|path| crate::components::audio::is_audio_path(path)));
        assert!(audio_gallery.siblings.iter().any(|p| p.file_name().is_some_and(|n| n == "Bar-Noir_Theme.ogg")));
        assert!(audio_gallery.siblings.iter().any(|p| p.extension().is_some_and(|e| e == "flac")));

        // The actual gallery session flattens the nested movie collection.
        let gallery = crate::components::viewer::ViewerSession::from_folder(root.clone());
        assert_eq!(gallery.siblings.len(), 213);
        assert!(gallery.siblings.iter().all(|path| is_video_path(path)));
        // ViewerSession canonicalizes paths, which on Windows adds the
        // `\\?\` verbatim prefix; compare the actual path tail.
        assert!(gallery.siblings[0].ends_with("movies/LQ_Liftoff.webm"));
        assert!(
            gallery.siblings[212].ends_with("lq_walkie/wk_idle_e07.webm"),
            "last gallery entry: {:?}",
            gallery.siblings[212]
        );

        // A real decoded preview frame, not a placeholder icon.
        let (w, h, pixels) = video_thumbnail(&first, 160, 90).expect("real LQ1 thumbnail");
        assert_eq!((w, h), (160, 90));
        assert_eq!(pixels.len(), 160 * 90 * 4);
        let alphas_are_opaque = pixels.chunks_exact(4).all(|p| p[3] == 255);
        let distinct_colors: std::collections::HashSet<[u8; 3]> = pixels
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2]])
            .collect();
        assert!(alphas_are_opaque);
        let visible_pixels = pixels
            .chunks_exact(4)
            .filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 24)
            .count();
        eprintln!(
            "real thumbnail: distinct colors={}, visible pixels={visible_pixels}/{}",
            distinct_colors.len(),
            w * h
        );
        assert!(
            distinct_colors.len() > 8 && visible_pixels > 500,
            "thumbnail should contain a real, non-black picture frame: colors={}, visible={visible_pixels}",
            distinct_colors.len()
        );

        // Previous/next works through the recursive movie collection and wraps.
        let ctx = egui::Context::default();
        let mut state = VideoState::default();
        state.open(&first, &ctx, None).unwrap();
        assert_eq!(state.playlist.len(), 213);
        assert_eq!(state.playlist_index, 0);
        state.play_relative(1, &ctx, None).unwrap();
        assert_eq!(state.playlist_index, 1);
        let second = state.session.as_ref().unwrap().path.clone();
        assert_ne!(second, first);
        assert_eq!(second, root.join("lq_cg").join("cabin_ride_01.webm"));
        pump(&mut state, &ctx, Duration::from_millis(900));
        assert!(state.session.as_ref().unwrap().texture.is_some(), "next movie rendered a frame");
        state.play_relative(-1, &ctx, None).unwrap();
        assert_eq!(state.playlist_index, 0);
        assert_eq!(state.session.as_ref().unwrap().path, first);
        state.play_relative(-1, &ctx, None).unwrap();
        assert_eq!(state.playlist_index, 212);
        // The folder-playlist DFS visits lq_walkie's own files before its
        // subfolders, so its final entry differs from the grid's global sort.
        assert!(state.session.as_ref().unwrap().path.ends_with("lq_walkie/seq/vcall8_mv_4.webm"));
        state.close(&ctx);
    }

    /// Opt-in sweep of the viewer decode path (Rust AES-GCM -> in-memory
    /// plaintext -> FFmpeg pipe -> RGBA -> egui texture) for every movie in an
    /// encrypted fixture directory supplied through `RPGMVIEWER_TEST_MOVIES`.
    #[test]
    #[ignore = "requires an opt-in encrypted movies fixture and bundled FFmpeg"]
    fn real_lqa1_all_213_movies_deliver_first_frame() {
        let root = PathBuf::from(
            std::env::var("RPGMVIEWER_TEST_MOVIES")
                .expect("set RPGMVIEWER_TEST_MOVIES to an encrypted movies fixture directory"),
        );
        assert!(root.is_dir(), "encrypted movies fixture is not present");
        let mut files: Vec<PathBuf> = walkdir::WalkDir::new(&root)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| entry.into_path())
            .filter(|path| is_video_path(path))
            .collect();
        files.sort();
        assert_eq!(files.len(), 213, "all bundled movies should be enumerated");

        let started = Instant::now();
        let mut checked = 0usize;
        for path in &files {
            let ctx = egui::Context::default();
            let mut state = VideoState::default();
            state.open(path, &ctx, None).unwrap_or_else(|err| {
                panic!("open failed for {}: {err}", path.display())
            });
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                pump(&mut state, &ctx, Duration::from_millis(8));
                let session = state.session.as_ref().unwrap();
                if let Some(error) = &session.error {
                    panic!("decode failed for {}: {error}", path.display());
                }
                if session.texture.is_some() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for first frame: {}",
                    path.display()
                );
            }
            let session = state.session.as_ref().unwrap();
            let texture = session.texture.as_ref().unwrap();
            assert_eq!(
                texture.size(),
                [
                    session.info.decode_width as usize,
                    session.info.decode_height as usize
                ],
                "texture dimensions for {}",
                path.display()
            );
            assert!(session.frames.len() <= FRAME_QUEUE + 2);
            assert!(session.info.fps > 0.0 && session.info.duration > Duration::ZERO);
            state.close(&ctx);
            checked += 1;
        }
        assert_eq!(checked, 213);
        eprintln!(
            "all {checked} LQA1 movies opened, authenticated, decoded a first frame and produced an egui texture in {:.1}s",
            started.elapsed().as_secs_f64()
        );
    }
}
