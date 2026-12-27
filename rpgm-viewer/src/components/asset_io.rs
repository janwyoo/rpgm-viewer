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
/// 1. `LQA1` is identified by its magic, not by the file name. The container
///    uses AES-256-GCM and authenticates the asset's path.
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
                "LQA1 解密失败：{err}"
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
    match decode_asset(src)? {
        Decoded::Image(image) => image
            .save(dest)
            .map_err(|err| format!("写入 {} 失败：{err}", dest.display())),
        Decoded::Audio => Err("这是音频文件，不能按图片另存".to_string()),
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


}
