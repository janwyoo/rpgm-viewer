//! LQA1 asset decryption using AES-256-GCM.
//!
//! Container layout:
//!
//! ```text
//! offset  size  contents
//!      0     4  ASCII magic "LQA1"
//!      4    12  per-file AES-GCM nonce
//!     16    16  AES-GCM authentication tag
//!     32     n  ciphertext (the plaintext has exactly the same length)
//! ```
//!
//! The 256-bit key is read from the `RPGMVIEWER_LQA1_KEY` environment variable.
//! The associated data is the lower-cased asset path relative to `www/`, such as
//! `img/pictures/image.png` or `audio/bgm/theme.ogg`.
use std::env;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};

use aes_gcm::aead::{AeadInPlace, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce, Tag};

use crate::types::{Error, Result};

pub const LQA1_MAGIC: &[u8; 4] = b"LQA1";
pub const LQA1_HEADER_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

fn parse_hex_key(value: &str) -> Result<[u8; 32]> {
    let value = value.trim();
    if value.len() != 64 { return Err(Error::InvalidKey); }
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let mut key = [0; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        let high = nibble(pair[0]).ok_or(Error::InvalidKey)?;
        let low = nibble(pair[1]).ok_or(Error::InvalidKey)?;
        key[index] = (high << 4) | low;
    }
    Ok(key)
}

fn configured_key() -> Result<[u8; 32]> {
    let value = env::var("RPGMVIEWER_LQA1_KEY").map_err(|_| Error::Lqa1KeyUnavailable)?;
    parse_hex_key(&value)
}
/// Whether `data` starts with the LQA1 container magic.
pub fn is_lqa1(data: &[u8]) -> bool {
    data.starts_with(LQA1_MAGIC)
}

/// Read only the four-byte magic of a file to identify LQA1 without loading
/// the whole asset (used when the full file-tree UI builds its entries).
pub fn is_lqa1_file(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|()| &magic == LQA1_MAGIC)
}

/// Derive the AES-GCM associated data from an asset's path.
///
/// Authentication uses the lower-cased path relative to `www/`.
/// The executable receives absolute paths on the command line and from file
/// pickers, so take the suffix starting at the right-most `img`, `audio`, or
/// `movies` directory component (the supported asset directories)
/// and join it with forward slashes.
///
/// Both `C:\Game\www\img\pictures\000.png` and
/// `img/pictures/000.png` therefore map to `img/pictures/000.png`.
pub fn aad_from_path(path: &Path) -> Option<String> {
    let components: Vec<&str> = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();

    // The last component is the file name; a media directory needs at least
    // one component after it.
    for index in (0..components.len().saturating_sub(1)).rev() {
        if matches!(
            components[index].to_ascii_lowercase().as_str(),
            "img" | "audio" | "movies"
        ) {
            return Some(components[index..].join("/").to_lowercase());
        }
    }
    None
}

/// Decrypt an LQA1 container with an explicit associated-data string and the
/// key configured in `RPGMVIEWER_LQA1_KEY`.
///
/// The tag in the file header is verified before any plaintext is returned.
/// Changing the nonce, tag, ciphertext, or associated data makes this return
/// [`Error::Lqa1AuthenticationFailed`].
pub fn decrypt_with_aad(data: &[u8], aad: &str) -> Result<Vec<u8>> {
    decrypt_with_key(data, aad, &configured_key()?)
}

fn decrypt_with_key(data: &[u8], aad: &str, key: &[u8; 32]) -> Result<Vec<u8>> {
    if data.len() < LQA1_HEADER_LEN { return Err(Error::Lqa1TooShort); }
    if !is_lqa1(data) { return Err(Error::NotLqa1); }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| Error::InvalidKey)?;
    let nonce = Nonce::from_slice(&data[4..4 + NONCE_LEN]);
    let tag = Tag::from_slice(&data[4 + NONCE_LEN..4 + NONCE_LEN + TAG_LEN]);
    let mut plaintext = data[LQA1_HEADER_LEN..].to_vec();
    cipher.decrypt_in_place_detached(nonce, aad.as_bytes(), &mut plaintext, tag)
        .map_err(|_| Error::Lqa1AuthenticationFailed)?;
    Ok(plaintext)
}
/// Decrypt an LQA1 file read from `path`, deriving the authenticated path
/// from the asset's location inside the expected `www` asset tree.
pub fn decrypt_for_path(data: &[u8], path: &Path) -> Result<Vec<u8>> {
    if data.len() < LQA1_HEADER_LEN {
        return Err(Error::Lqa1TooShort);
    }
    if !is_lqa1(data) {
        return Err(Error::NotLqa1);
    }
    let aad = aad_from_path(path).ok_or(Error::Lqa1PathUnavailable)?;
    decrypt_with_aad(data, &aad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const TEST_KEY: [u8; 32] = [0x5a; 32];

    fn decrypt_with_test_key(data: &[u8], aad: &str) -> Result<Vec<u8>> {
        super::decrypt_with_key(data, aad, &TEST_KEY)
    }

    fn encrypt_for_test(plaintext: &[u8], aad: &str) -> Vec<u8> {
        let cipher = Aes256Gcm::new_from_slice(&TEST_KEY).unwrap();
        let nonce_bytes = [0x5a; NONCE_LEN];
        let nonce = Nonce::from_slice(&nonce_bytes);
        let mut ciphertext = plaintext.to_vec();
        let tag = cipher
            .encrypt_in_place_detached(nonce, aad.as_bytes(), &mut ciphertext)
            .unwrap();

        let mut result = Vec::with_capacity(LQA1_HEADER_LEN + ciphertext.len());
        result.extend_from_slice(LQA1_MAGIC);
        result.extend_from_slice(&nonce_bytes);
        result.extend_from_slice(&tag);
        result.extend_from_slice(&ciphertext);
        result
    }

    #[test]
    fn parses_external_hex_key() {
        assert_eq!(parse_hex_key(&"ab".repeat(32)).unwrap(), [0xab; 32]);
        assert_eq!(parse_hex_key(&"CD".repeat(32)).unwrap(), [0xcd; 32]);
        assert!(matches!(parse_hex_key("short"), Err(Error::InvalidKey)));
        assert!(matches!(parse_hex_key(&"gg".repeat(32)), Err(Error::InvalidKey)));
    }
    #[test]
    fn test_key_is_32_bytes() {
        assert_eq!(TEST_KEY.len(), 32);
        assert_eq!(LQA1_HEADER_LEN, NONCE_LEN + TAG_LEN + 4);
    }

    #[test]
    fn decrypts_authentic_container_and_keeps_exact_plaintext_length() {
        let plain = b"\x89PNG\r\n\x1a\nsynthetic LQA1 payload with non-block length";
        let encrypted = encrypt_for_test(plain, "img/pictures/test.png");
        assert!(is_lqa1(&encrypted));
        let restored = decrypt_with_test_key(&encrypted, "img/pictures/test.png").unwrap();
        assert_eq!(restored, plain);
        assert_eq!(restored.len(), encrypted.len() - LQA1_HEADER_LEN);
    }

    #[test]
    fn authenticates_path_and_ciphertext() {
        let encrypted = encrypt_for_test(b"payload", "img/pictures/000.png");
        assert!(matches!(
            decrypt_with_test_key(&encrypted, "img/pictures/001.png"),
            Err(Error::Lqa1AuthenticationFailed)
        ));
        assert!(matches!(
            decrypt_with_test_key(&encrypted, "IMG/PICTURES/000.PNG"),
            Err(Error::Lqa1AuthenticationFailed)
        ));

        let mut changed = encrypted.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(matches!(
            decrypt_with_test_key(&changed, "img/pictures/000.png"),
            Err(Error::Lqa1AuthenticationFailed)
        ));

        let mut changed_tag = encrypted.clone();
        changed_tag[16] ^= 1;
        assert!(matches!(
            decrypt_with_test_key(&changed_tag, "img/pictures/000.png"),
            Err(Error::Lqa1AuthenticationFailed)
        ));
    }

    #[test]
    fn rejects_non_lqa1_and_truncated_data() {
        let png = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
        assert!(!is_lqa1(&png));
        assert!(matches!(
            decrypt_with_test_key(&png, "img/pictures/plain.png"),
            Err(Error::Lqa1TooShort)
        ));
        assert!(matches!(
            decrypt_with_test_key(b"LQA1", "img/pictures/x.png"),
            Err(Error::Lqa1TooShort)
        ));
        let mut long = png.to_vec();
        long.extend_from_slice(&[0; 32]);
        assert!(matches!(
            decrypt_with_test_key(&long, "img/pictures/plain.png"),
            Err(Error::NotLqa1)
        ));
    }

    #[test]
    fn derives_case_insensitive_aad_from_absolute_and_relative_paths() {
        assert_eq!(
            aad_from_path(Path::new(r"C:\Games\RPG\www\img\pictures\EB-5.PNG")).as_deref(),
            Some("img/pictures/eb-5.png")
        );
        assert_eq!(
            aad_from_path(Path::new("img/pictures/0019_1.png")).as_deref(),
            Some("img/pictures/0019_1.png")
        );
        assert_eq!(
            aad_from_path(Path::new(r"D:\www\audio\Bgm\Theme.M4A")).as_deref(),
            Some("audio/bgm/theme.m4a")
        );
        assert_eq!(
            aad_from_path(Path::new(r"D:\www\movies\lq_cg\clip.webm")).as_deref(),
            Some("movies/lq_cg/clip.webm")
        );
    }

    #[test]
    fn derives_unicode_aad_the_same_way_as_javascript_lowercase() {
        let p = PathBuf::from(r"C:\www\audio\bgm\1スローピストン.ogg");
        assert_eq!(
            aad_from_path(&p).as_deref(),
            Some("audio/bgm/1スローピストン.ogg")
        );
        let p = PathBuf::from(r"C:\www\img\Pictures\ABC.png");
        assert_eq!(aad_from_path(&p).as_deref(), Some("img/pictures/abc.png"));
    }

    #[test]
    fn path_based_decryption_rejects_paths_outside_media_tree() {
        let encrypted = encrypt_for_test(b"data", "img/pictures/x.png");
        let wrong = Path::new(r"C:\Downloads\x.png");
        assert!(aad_from_path(wrong).is_none());
        assert!(matches!(
            decrypt_for_path(&encrypted, wrong),
            Err(Error::Lqa1PathUnavailable)
        ));
        let right = Path::new(r"C:\Temp\www\IMG\Pictures\X.PNG");
        let aad = aad_from_path(right).unwrap();
        assert_eq!(decrypt_with_test_key(&encrypted, &aad).unwrap(), b"data");
    }
}

