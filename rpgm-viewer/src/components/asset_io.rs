//! Shared asset decoding plus PNG export (used by the viewer, the gallery and
//! the full UI's "save as" actions).

use std::path::{Path, PathBuf};

use log::debug;
use rpgm_enc::{Decrypter, FileExtension};

/// Decoded result of a single asset.
pub enum Decoded {
    Image(image::DynamicImage),
    Audio,
}

/// Return the plaintext bytes of a supported image/audio asset.
///
/// This is the single place where the reader chooses a decryption backend:
/// 1. `LQA1` is identified by its magic, not by the file name. The custom
///    game container uses AES-256-GCM and authenticates the asset's path.
/// 2. Standard RPG Maker MV/MZ files keep using the existing XOR decrypter,
///    either with the configured key or with a key detected from the header.
/// 3. Already plain files are returned unchanged.
///
/// `configured` is the optional key from the full UI's encryption settings;
/// viewer mode and gallery thumbnails simply pass `None` and still work for
/// both LQA1 and auto-detectable MV/MZ assets.
pub fn decode_media_bytes(
    path: &Path,
    data: Vec<u8>,
    configured: Option<&Decrypter>,
) -> Result<Vec<u8>, String> {
    if rpgm_enc::lqa1::is_lqa1(&data) {
        debug!("decode: decrypting LQA1 AES-256-GCM asset {:?}", path);
        return rpgm_enc::lqa1::decrypt_for_path(&data, path).map_err(|err| {
            format!(
                "LQA1 解密失败（文件被修改，或不在游戏的 www/img、www/audio、www/movies 目录结构中）：{err}"
            )
        });
    }

    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let Some(file_ext) = FileExtension::from_str(&ext) else {
        return Ok(data);
    };
    // As in the original Decrypter, M4A-family entries are already plain.
    if !file_ext.is_encrypted()
        || matches!(
            file_ext,
            FileExtension::M4A | FileExtension::M4A_ | FileExtension::RPGMVM
        )
    {
        return Ok(data);
    }

    let detected;
    let decrypter = match configured.filter(|decrypter| decrypter.key.is_some()) {
        Some(configured) => configured,
        None => {
            let key = Decrypter::detect_key(&data, file_ext).ok_or_else(|| {
                "未能从文件头识别出加密密钥（该文件可能用了自定义加密参数）".to_string()
            })?;
            detected = Decrypter::new(Some(key));
            &detected
        }
    };
    let content = decrypter
        .decrypt(&data, file_ext)
        .map_err(|err| format!("解密失败：{err}"))?;
    Ok(decrypter
        .restore_header(&content, file_ext)
        .unwrap_or(content))
}

/// Read, decrypt (when needed) and decode one asset.
pub fn decode_asset(path: &Path) -> Result<Decoded, String> {
    let data = std::fs::read(path).map_err(|err| format!("无法读取文件：{err}"))?;

    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "ogg" | "ogg_" | "rpgmvo" | "mp3" | "m4a" | "m4a_" | "rpgmvm" | "wav" | "flac"
    ) {
        return Ok(Decoded::Audio);
    }

    let bytes = decode_media_bytes(path, data, None)?;

    image::load_from_memory(&bytes)
        .map(Decoded::Image)
        .map_err(|err| format!("无法解码图片：{err}"))
}

/// Extensions the app treats as a picture (encrypted or plain).
pub fn is_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "png_" | "rpgmvp" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tga" | "tif" | "tiff"
    )
}

/// Decrypt one picture and write it as PNG. `dest` should end in `.png`.
pub fn export_image(src: &Path, dest: &Path) -> Result<(), String> {
    if same_file(src, dest) {
        return Err("不能覆盖源素材；请选择其它保存位置".to_string());
    }
    match decode_asset(src)? {
        Decoded::Image(image) => image
            .save(dest)
            .map_err(|err| format!("写入 {} 失败：{err}", dest.display())),
        Decoded::Audio => Err("这是音频文件，不能按图片另存".to_string()),
    }
}

/// The three kinds of media users browse in the lightweight grid/viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Image,
    Audio,
    Video,
}

impl MediaKind {
    pub fn of_path(path: &Path) -> Option<Self> {
        if is_image_path(path) {
            Some(Self::Image)
        } else if crate::components::audio::is_audio_path(path) {
            Some(Self::Audio)
        } else if crate::components::video::is_video_path(path) {
            Some(Self::Video)
        } else {
            None
        }
    }

    /// Noun used by the type-specific viewer/grid menus.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Audio => "音频",
            Self::Video => "视频",
        }
    }

    pub fn action_label(self) -> &'static str {
        match self {
            Self::Image => "查看图片",
            Self::Audio => "播放音频",
            Self::Video => "播放视频",
        }
    }

    /// Subfolder for quick saves in the user's export directory.
    pub fn export_folder(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Audio => "音频",
            Self::Video => "视频",
        }
    }
}

/// Plain file extension used when exporting a source asset.
///
/// Encrypted RPG Maker suffixes are mapped back to their real container;
/// images are always exported as PNG by [`export_image`].
pub fn export_extension(src: &Path) -> String {
    if is_image_path(src) {
        return "png".to_string();
    }
    let ext = src
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "ogg_" | "rpgmvo" => "ogg".to_string(),
        "m4a_" | "rpgmvm" => "m4a".to_string(),
        "png_" | "rpgmvp" => "png".to_string(),
        other => other.to_string(),
    }
}

/// Suggested plain file name for saving/exporting one source asset.
pub fn export_file_name(src: &Path) -> String {
    let stem = src
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "asset".to_string());
    let ext = export_extension(src);
    if ext.is_empty() {
        stem
    } else {
        format!("{stem}.{ext}")
    }
}

fn same_file(src: &Path, dest: &Path) -> bool {
    match (std::fs::canonicalize(src), std::fs::canonicalize(dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => src == dest,
    }
}

/// Decrypt one audio asset and write its original/plain container bytes.
pub fn export_audio(src: &Path, dest: &Path) -> Result<(), String> {
    if !crate::components::audio::is_audio_path(src) {
        return Err("这不是支持的音频文件".to_string());
    }
    if same_file(src, dest) {
        return Err("不能覆盖源素材；请选择其它保存位置".to_string());
    }
    let data = std::fs::read(src).map_err(|err| format!("无法读取文件：{err}"))?;
    let plain = decode_media_bytes(src, data, None)?;
    std::fs::write(dest, plain).map_err(|err| format!("写入 {} 失败：{err}", dest.display()))
}

/// Decrypt one video asset and write its plain container (for LQA1, WebM).
/// No transcoding or re-encoding is done.
pub fn export_video(src: &Path, dest: &Path) -> Result<(), String> {
    if !crate::components::video::is_video_path(src) {
        return Err("这不是支持的视频文件".to_string());
    }
    if same_file(src, dest) {
        return Err("不能覆盖源素材；请选择其它保存位置".to_string());
    }
    let data = std::fs::read(src).map_err(|err| format!("无法读取文件：{err}"))?;
    let plain = decode_media_bytes(src, data, None)?;
    std::fs::write(dest, plain).map_err(|err| format!("写入 {} 失败：{err}", dest.display()))
}

/// Unified single-item export for pictures, audio and video.
pub fn export_media(src: &Path, dest: &Path) -> Result<(), String> {
    match MediaKind::of_path(src) {
        Some(MediaKind::Image) => export_image(src, dest),
        Some(MediaKind::Audio) => export_audio(src, dest),
        Some(MediaKind::Video) => export_video(src, dest),
        None => Err("不支持的媒体文件类型".to_string()),
    }
}

/// Pick a path that does not exist yet by appending " (1)", " (2)", …
pub fn unique_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "image".to_string());
    let ext = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_string())
        .unwrap_or_default();

    for index in 1..=9999 {
        let name = if ext.is_empty() {
            format!("{stem} ({index})")
        } else {
            format!("{stem} ({index}).{ext}")
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    path
}

/// Pictures directly inside `dir`, sorted by name.
pub fn collect_images_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_image_path(path))
        .collect();
    files.sort();
    files
}

/// What a "save as" run produced, shown to the user afterwards.
pub struct ExportReport {
    pub saved: usize,
    pub failed: usize,
    pub dest: PathBuf,
    pub errors: Vec<String>,
}

/// Export every picture in `sources` into `dest_dir` as PNG.
///
/// Runs on a worker thread; the callback is called after each file so callers
/// could show progress (currently unused).
pub fn export_batch(
    sources: &[PathBuf],
    dest_dir: &Path,
    mut on_progress: impl FnMut(usize, usize),
) -> ExportReport {
    let mut saved = 0;
    let mut failed = 0;
    let mut errors = Vec::new();
    let total = sources.len();

    for (index, src) in sources.iter().enumerate() {
        if !is_image_path(src) {
            continue;
        }
        let stem = src
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "image".to_string());
        let dest = unique_path(dest_dir.join(format!("{stem}.png")));
        match export_image(src, &dest) {
            Ok(()) => saved += 1,
            Err(err) => {
                failed += 1;
                if errors.len() < 20 {
                    errors.push(format!("{}：{err}", src.display()));
                }
            }
        }
        on_progress(index + 1, total);
    }

    ExportReport {
        saved,
        failed,
        dest: dest_dir.to_path_buf(),
        errors,
    }
}

/// Unified batch export: each selected item is decrypted and written in its
/// proper plain format (PNG / original audio container / original video
/// container). Existing files are never overwritten; ` (1)` etc. are appended.
pub fn export_media_batch(
    sources: &[PathBuf],
    dest_dir: &Path,
    mut on_progress: impl FnMut(usize, usize),
) -> ExportReport {
    let mut saved = 0;
    let mut failed = 0;
    let mut errors = Vec::new();
    let total = sources.len();
    for (index, src) in sources.iter().enumerate() {
        if MediaKind::of_path(src).is_none() {
            continue;
        }
        let dest = unique_path(dest_dir.join(export_file_name(src)));
        match export_media(src, &dest) {
            Ok(()) => saved += 1,
            Err(err) => {
                failed += 1;
                if errors.len() < 20 {
                    errors.push(format!("{}：{err}", src.display()));
                }
            }
        }
        on_progress(index + 1, total);
    }
    ExportReport {
        saved,
        failed,
        dest: dest_dir.to_path_buf(),
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rpgm_enc::{Decrypter, FileExtension, Key};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rpgm-viewer-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_encrypted_png(dir: &Path, name: &str, size: u32) -> PathBuf {
        let image = image::DynamicImage::new_rgba8(size, size);
        let mut plain = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut plain, image::ImageFormat::Png)
            .unwrap();

        let key = Key::new("00112233445566778899aabbccddeeff").unwrap();
        let decrypter = Decrypter::new(Some(key));
        let encrypted = decrypter
            .encrypt(plain.get_ref(), FileExtension::PNG_)
            .unwrap();

        let path = dir.join(name);
        std::fs::write(&path, encrypted).unwrap();
        path
    }

    #[test]
    fn exports_one_encrypted_picture_as_png() {
        let dir = temp_dir("single");
        let source = write_encrypted_png(&dir, "hero.png_", 24);
        let dest = dir.join("out").join("hero.png");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();

        export_image(&source, &dest).expect("export should succeed");
        assert!(dest.exists(), "PNG should be written");

        let decoded = image::open(&dest).expect("output should be a valid PNG");
        assert_eq!((decoded.width(), decoded.height()), (24, 24));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_a_folder_and_reports_counts() {
        let dir = temp_dir("batch");
        let a = write_encrypted_png(&dir, "a.png_", 16);
        let b = write_encrypted_png(&dir, "b.rpgmvp", 32);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        let report = export_batch(&[a, b], &out, |_, _| {});
        assert_eq!(report.saved, 2, "both pictures should be saved");
        assert_eq!(report.failed, 0);
        assert!(out.join("a.png").exists());
        assert!(out.join("b.png").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_overwrites_an_existing_export() {
        let dir = temp_dir("unique");
        let source = write_encrypted_png(&dir, "c.png_", 8);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        export_batch(&[source.clone()], &out, |_, _| {});
        export_batch(&[source], &out, |_, _| {});

        assert!(out.join("c.png").exists());
        assert!(out.join("c (1).png").exists(), "second run must not overwrite");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_audio_and_non_images() {
        let dir = temp_dir("skip");
        let audio = dir.join("song.ogg_");
        std::fs::write(&audio, b"OggS").unwrap();
        let notes = dir.join("readme.txt");
        std::fs::write(&notes, b"hi").unwrap();
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        let report = export_batch(&[audio, notes], &out, |_, _| {});
        assert_eq!(report.saved, 0);
        assert_eq!(report.failed, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    // Synthetic 24x16 RGBA PNG, encrypted by the same LQA1 algorithm and
    // game key. Its AES-GCM AAD is `img/pictures/lqa1-test.png`.
    const LQA1_TEST_PNG: &[u8] =
        include_bytes!("../../tests/fixtures/img/pictures/lqa1-test.png");
    // Synthetic 0.15 s 440 Hz PCM WAV encrypted for `audio/se/lqa1-test.wav`.
    const LQA1_TEST_WAV: &[u8] =
        include_bytes!("../../tests/fixtures/audio/se/lqa1-test.wav");

    fn write_lqa1(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn decodes_and_exports_lqa1_picture_named_with_plain_png_extension() {
        let dir = temp_dir("lqa1-picture");
        let source = dir.join("www").join("img").join("pictures").join("lqa1-test.png");
        write_lqa1(&source, LQA1_TEST_PNG);
        assert_eq!(&std::fs::read(&source).unwrap()[..4], b"LQA1");

        // The extension is `.png`, yet no key is supplied by the caller.
        match decode_asset(&source).expect("LQA1 should be detected by magic") {
            Decoded::Image(image) => assert_eq!((image.width(), image.height()), (24, 16)),
            Decoded::Audio => panic!("fixture is an image"),
        }

        let dest = dir.join("exported.png");
        export_image(&source, &dest).expect("LQA1 picture should export as plain PNG");
        let decoded = image::open(&dest).expect("export should be a valid PNG");
        assert_eq!((decoded.width(), decoded.height()), (24, 16));
        assert_ne!(&std::fs::read(&dest).unwrap()[..4], b"LQA1");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_lqa1_audio_payload_with_the_same_backend() {
        let dir = temp_dir("lqa1-audio");
        let source = dir.join("www").join("audio").join("se").join("lqa1-test.wav");
        write_lqa1(&source, LQA1_TEST_WAV);
        assert!(matches!(decode_asset(&source), Ok(Decoded::Audio)));

        let raw = std::fs::read(&source).unwrap();
        let plain = decode_media_bytes(&source, raw, None).expect("LQA1 audio should decrypt");
        assert!(plain.starts_with(b"RIFF"));
        assert_eq!(&plain[8..12], b"WAVE");
        let decoder =
            rodio::Decoder::try_from(std::io::Cursor::new(plain)).expect("valid PCM WAV");
        assert!(decoder.count() > 500);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lqa1_path_is_authenticated() {
        let dir = temp_dir("lqa1-wrong-path");
        // Same bytes and key, but the AAD no longer matches `img/pictures/...`.
        let moved = dir.join("lqa1-test.png");
        write_lqa1(&moved, LQA1_TEST_PNG);
        let err = decode_asset(&moved).err().expect("path check must fail");
        assert!(err.contains("LQA1"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unified_media_kinds_and_export_names_are_type_specific() {
        assert_eq!(MediaKind::of_path(Path::new("a.PNG")), Some(MediaKind::Image));
        assert_eq!(MediaKind::of_path(Path::new("a.ogg_")), Some(MediaKind::Audio));
        assert_eq!(MediaKind::of_path(Path::new("a.webm")), Some(MediaKind::Video));
        assert_eq!(MediaKind::of_path(Path::new("a.txt")), None);
        assert_eq!(MediaKind::Image.noun(), "图片");
        assert_eq!(MediaKind::Audio.noun(), "音频");
        assert_eq!(MediaKind::Video.noun(), "视频");
        assert_eq!(export_file_name(Path::new("song.ogg_")), "song.ogg");
        assert_eq!(export_file_name(Path::new("voice.rpgmvm")), "voice.m4a");
        assert_eq!(export_file_name(Path::new("clip.webm")), "clip.webm");
        assert_eq!(export_file_name(Path::new("still.rpgmvp")), "still.png");
    }

    #[test]
    fn unified_export_decrypts_audio_and_preserves_plain_video_bytes() {
        let dir = temp_dir("unified-single");
        let audio_src = dir.join("www").join("audio").join("se").join("lqa1-test.wav");
        write_lqa1(&audio_src, LQA1_TEST_WAV);
        let audio_dest = dir.join("song.wav");
        export_media(&audio_src, &audio_dest).expect("audio export");
        let plain = std::fs::read(&audio_dest).unwrap();
        assert!(plain.starts_with(b"RIFF"));
        assert_ne!(&plain[..4], b"LQA1");
        assert!(rodio::Decoder::try_from(std::io::Cursor::new(plain)).is_ok());

        let video_src = dir.join("clip.webm");
        let video_plain = b"\x1a\x45\xdf\xa3synthetic-plain-webm-for-export";
        std::fs::write(&video_src, video_plain).unwrap();
        let video_dest = dir.join("clip-saved.webm");
        export_media(&video_src, &video_dest).expect("video export");
        assert_eq!(std::fs::read(&video_dest).unwrap(), video_plain);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unified_batch_saves_mixed_image_audio_video_without_overwrite() {
        let dir = temp_dir("unified-batch");
        let image_src = dir.join("www").join("img").join("pictures").join("lqa1-test.png");
        write_lqa1(&image_src, LQA1_TEST_PNG);
        let audio_src = dir.join("www").join("audio").join("se").join("lqa1-test.wav");
        write_lqa1(&audio_src, LQA1_TEST_WAV);
        let video_src = dir.join("clip.webm");
        let video_plain = b"\x1a\x45\xdf\xa3synthetic-plain-webm-for-batch";
        std::fs::write(&video_src, video_plain).unwrap();
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let sources = vec![image_src, audio_src, video_src];
        let report = export_media_batch(&sources, &out, |_, _| {});
        assert_eq!((report.saved, report.failed), (3, 0));
        assert!(std::fs::read(out.join("lqa1-test.png")).unwrap().starts_with(b"\x89PNG"));
        assert!(std::fs::read(out.join("lqa1-test.wav")).unwrap().starts_with(b"RIFF"));
        assert_eq!(std::fs::read(out.join("clip.webm")).unwrap(), video_plain);

        let again = export_media_batch(&sources, &out, |_, _| {});
        assert_eq!((again.saved, again.failed), (3, 0));
        assert!(out.join("clip (1).webm").exists(), "existing export must not be overwritten");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "requires opt-in real encrypted media fixtures"]
    fn real_lqa1_three_media_export_single_and_batch() {
        let game = PathBuf::from(
            std::env::var("RPGMVIEWER_TEST_WWW")
                .expect("set RPGMVIEWER_TEST_WWW to an encrypted asset directory to run this opt-in test"),
        );
        let image = game.join("img").join("system").join("Balloon.png");
        let audio = game.join("audio").join("bgm").join("Bar-Noir_Theme.ogg");
        let video = game.join("movies").join("lq_cg").join("cabin_ride_01.webm");
        let out = std::env::temp_dir().join(format!("rpgm-real-media-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();

        // Single / Save As use this same export_media operation.
        for (source, kind) in [(&image, MediaKind::Image), (&audio, MediaKind::Audio), (&video, MediaKind::Video)] {
            assert_eq!(MediaKind::of_path(source), Some(kind));
            let dest = out.join(export_file_name(source));
            export_media(source, &dest).unwrap_or_else(|err| panic!("export {}: {err}", source.display()));
            let bytes = std::fs::read(&dest).unwrap();
            assert_ne!(&bytes[..4], b"LQA1");
            match kind {
                MediaKind::Image => {
                    let decoded = image::open(&dest).expect("valid exported PNG");
                    assert_eq!((decoded.width(), decoded.height()), (384, 720));
                    assert!(bytes.starts_with(b"\x89PNG"));
                }
                MediaKind::Audio => {
                    assert!(bytes.starts_with(b"OggS"));
                    assert_eq!(bytes.len(), 5_521_364);
                    assert!(rodio::Decoder::try_from(std::io::Cursor::new(bytes)).expect("exported OGG decodes").count() > 100_000);
                }
                MediaKind::Video => {
                    assert!(bytes.starts_with(b"\x1a\x45\xdf\xa3"));
                    assert_eq!(bytes.len(), 2_308_626);
                }
            }
        }

        let batch_dir = out.join("batch");
        std::fs::create_dir_all(&batch_dir).unwrap();
        let report = export_media_batch(&[image, audio, video], &batch_dir, |_, _| {});
        assert_eq!((report.saved, report.failed), (3, 0), "{:?}", report.errors);
        assert!(batch_dir.join("Balloon.png").exists());
        assert!(batch_dir.join("Bar-Noir_Theme.ogg").exists());
        assert!(batch_dir.join("cabin_ride_01.webm").exists());
        let _ = std::fs::remove_dir_all(&out);
    }
}
