use rodio::{
    ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate,
    buffer::SamplesBuffer, source::Source,
};
use rpgm_enc::{Decrypter, FileExtension};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub mod ui;

#[derive(Clone, Default)]
pub struct TrackMetadata {
    pub filename: String,
    pub duration: Duration,
}

/// What happens when the current track ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PlayMode {
    /// Repeat the list forever (wrap from the last track to the first).
    #[default]
    RepeatAll,
    /// Repeat the current track forever.
    RepeatOne,
    /// Play the current track once, then stay stopped.
    PlayOnce,
}

impl PlayMode {
    pub fn label(self) -> &'static str {
        match self {
            PlayMode::RepeatAll => "🔁 列表循环",
            PlayMode::RepeatOne => "🔂 单曲循环",
            PlayMode::PlayOnce => "➡ 单次播放",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            PlayMode::RepeatAll => "🔁",
            PlayMode::RepeatOne => "🔂",
            PlayMode::PlayOnce => "➡",
        }
    }

    /// Next mode, for the one-button cycle in the slim bar.
    pub fn next(self) -> Self {
        match self {
            PlayMode::RepeatAll => PlayMode::RepeatOne,
            PlayMode::RepeatOne => PlayMode::PlayOnce,
            PlayMode::PlayOnce => PlayMode::RepeatAll,
        }
    }
}

/// One entry of the (very small) built-in playlist.
#[derive(Clone, Debug)]
pub struct PlaylistItem {
    pub path: PathBuf,
    pub name: String,
}

impl PlaylistItem {
    fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        Self { path, name }
    }
}

/// Extensions this player knows how to hand to the decoder (plain or encrypted).
pub fn is_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "ogg" | "ogg_" | "rpgmvo" | "mp3" | "m4a" | "m4a_" | "rpgmvm"
            )
        })
        .unwrap_or(false)
}

/// Audio files directly inside `dir`, sorted by file name.
pub fn collect_playlist_in(dir: &Path) -> Vec<PlaylistItem> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items: Vec<PlaylistItem> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_audio_path(path))
        .map(PlaylistItem::new)
        .collect();
    items.sort_by_key(|item| item.name.to_ascii_lowercase());
    items
}

pub struct AudioState {
    _stream: Option<MixerDeviceSink>,
    player: Option<Player>,
    current_samples: Option<(ChannelCount, SampleRate, Vec<f32>)>,
    current_audio_name: Option<String>,
    current_metadata: TrackMetadata,
    volume: f32,
    playlist: Vec<PlaylistItem>,
    index: Option<usize>,
    mode: PlayMode,
}

impl Default for AudioState {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioState {
    pub fn new() -> Self {
        let stream = Self::try_init_stream();
        Self {
            _stream: stream,
            player: None,
            current_samples: None,
            current_audio_name: None,
            current_metadata: TrackMetadata::default(),
            volume: 1.0,
            playlist: Vec::new(),
            index: None,
            mode: PlayMode::default(),
        }
    }

    fn try_init_stream() -> Option<MixerDeviceSink> {
        match DeviceSinkBuilder::open_default_sink() {
            Ok(mut stream) => {
                stream.log_on_drop(false);
                Some(stream)
            }
            Err(e) => {
                log::warn!("Audio output device not ready or blocked by browser: {}", e);
                None
            }
        }
    }

    pub fn play_audio(
        &mut self,
        filename: &str,
        raw: &[u8],
        decrypter: Option<&Decrypter>,
    ) -> Result<(), String> {
        self.stop_audio();

        if self._stream.is_none() {
            self._stream = Self::try_init_stream();
        }

        let stream = self
            ._stream
            .as_ref()
            .ok_or("没有可用的音频输出设备，请授予音频权限。")?;

        let ext_str = Path::new(filename)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");

        let data = match FileExtension::from_str(ext_str) {
            Some(ext) if ext.is_encrypted() => {
                let decrypter = decrypter.ok_or_else(|| {
                    "这个音频是加密的，请先在「加密设置」里填写密钥。".to_string()
                })?;
                let decrypted = decrypter
                    .decrypt(raw, ext)
                    .map_err(|e| format!("Failed to decrypt audio: {}", e))?;
                decrypter
                    .restore_header(&decrypted, ext)
                    .map_err(|e| format!("Failed to restore audio header: {}", e))?
            }
            _ => raw.to_vec(),
        };

        let cursor = std::io::Cursor::new(data);
        let decoder = Decoder::try_from(cursor)
            .map_err(|e| format!("Failed to decode audio format: {}", e))?;

        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        let samples: Vec<f32> = decoder.collect();

        let duration_secs =
            samples.len() as f64 / (sample_rate.get() as f64 * channels.get() as f64);
        let duration = Duration::from_secs_f64(duration_secs);

        let source = SamplesBuffer::new(channels, sample_rate, samples.clone());
        let player = Player::connect_new(stream.mixer());
        player.set_volume(self.volume);
        player.append(source);
        player.play();

        self.current_samples = Some((channels, sample_rate, samples));
        self.current_metadata = TrackMetadata {
            filename: filename.to_string(),
            duration,
        };
        self.player = Some(player);
        self.current_audio_name = Some(filename.to_string());

        Ok(())
    }

    pub fn stop_audio(&mut self) {
        if let Some(player) = self.player.take() {
            player.clear();
        }
        self.current_audio_name = None;
        self.current_samples = None;
        self.index = None;
    }

    pub fn pause_audio(&mut self) {
        if let Some(player) = &self.player {
            player.pause();
        }
    }

    pub fn resume_audio(&mut self) {
        if let Some(player) = &self.player {
            if player.empty() {
                self.replay_current();
            } else {
                player.play();
            }
        }
    }

    fn replay_current(&mut self) {
        if let (Some(stream), Some((channels, sample_rate, samples))) =
            (&self._stream, &self.current_samples)
        {
            let player = Player::connect_new(stream.mixer());
            player.set_volume(self.volume);
            let source = SamplesBuffer::new(*channels, *sample_rate, samples.clone());
            player.append(source);
            player.play();
            self.player = Some(player);
        }
    }

    pub fn seek_to_percent(&mut self, percent: f32) {
        let total = self.current_metadata.duration;
        if total <= Duration::ZERO {
            return;
        }
        let target = total.mul_f32(percent.clamp(0.0, 1.0));

        if let Some(player) = &self.player {
            if player.empty() {
                if let (Some(stream), Some((channels, sample_rate, samples))) =
                    (&self._stream, &self.current_samples)
                {
                    let new_player = Player::connect_new(stream.mixer());
                    new_player.set_volume(self.volume);
                    let source = SamplesBuffer::new(*channels, *sample_rate, samples.clone());
                    new_player.append(source);
                    let _ = new_player.try_seek(target);
                    new_player.play();
                    self.player = Some(new_player);
                    return;
                }
            }

            if player.try_seek(target).is_err() {
                if let (Some(stream), Some((channels, sample_rate, samples))) =
                    (&self._stream, &self.current_samples)
                {
                    let new_player = Player::connect_new(stream.mixer());
                    new_player.set_volume(self.volume);
                    let source = SamplesBuffer::new(*channels, *sample_rate, samples.clone());
                    new_player.append(source);
                    let _ = new_player.try_seek(target);
                    new_player.play();
                    self.player = Some(new_player);
                }
            }
        }
    }

    pub fn get_current_position(&self) -> f32 {
        let total = self.current_metadata.duration.as_secs_f32();
        if total <= 0.0 {
            return 0.0;
        }
        let pos = self
            .player
            .as_ref()
            .map(|p| {
                if p.empty() {
                    total
                } else {
                    p.get_pos().as_secs_f32()
                }
            })
            .unwrap_or(0.0);
        (pos / total).clamp(0.0, 1.0)
    }

    pub fn get_current_time(&self) -> Duration {
        self.player
            .as_ref()
            .map(|p| {
                if p.empty() {
                    self.current_metadata.duration
                } else {
                    p.get_pos()
                }
            })
            .unwrap_or(Duration::from_secs(0))
    }

    pub fn get_current_metadata(&self) -> TrackMetadata {
        self.current_metadata.clone()
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(player) = &self.player {
            player.set_volume(self.volume);
        }
    }

    pub fn get_volume(&self) -> f32 {
        self.volume
    }

    pub fn is_playing(&self) -> bool {
        self.player
            .as_ref()
            .map_or(false, |p| !p.is_paused() && !p.empty())
    }

    pub fn is_audio_loaded(&self) -> bool {
        self.current_audio_name.is_some()
    }

    pub fn playlist(&self) -> &[PlaylistItem] {
        &self.playlist
    }

    pub fn current_index(&self) -> Option<usize> {
        self.index
    }

    /// Replace the playlist and start playing entry `start`.
    pub fn play_playlist_from(
        &mut self,
        items: Vec<PlaylistItem>,
        start: usize,
        decrypter: Option<&Decrypter>,
    ) -> Result<(), String> {
        self.playlist = items;
        self.play_index(start, decrypter)
    }

    /// Play one entry of the current playlist.
    pub fn play_index(
        &mut self,
        index: usize,
        decrypter: Option<&Decrypter>,
    ) -> Result<(), String> {
        let Some(item) = self.playlist.get(index).cloned() else {
            return Err("播放列表是空的".to_string());
        };
        let raw = std::fs::read(&item.path)
            .map_err(|err| format!("无法读取 {}：{err}", item.path.display()))?;
        self.play_audio(&item.name, &raw, decrypter)?;
        self.index = Some(index);
        Ok(())
    }

    pub fn next(&mut self, decrypter: Option<&Decrypter>) {
        if let Some(index) = self.index {
            if index + 1 < self.playlist.len() {
                if let Err(err) = self.play_index(index + 1, decrypter) {
                    log::warn!("切换到下一首失败：{err}");
                    self.stop_audio();
                }
            }
        }
    }

    pub fn previous(&mut self, decrypter: Option<&Decrypter>) {
        if let Some(index) = self.index {
            if index > 0 {
                if let Err(err) = self.play_index(index - 1, decrypter) {
                    log::warn!("切换到上一首失败：{err}");
                    self.stop_audio();
                }
            }
        }
    }

    pub fn play_mode(&self) -> PlayMode {
        self.mode
    }

    pub fn set_play_mode(&mut self, mode: PlayMode) {
        self.mode = mode;
    }

    /// Called once per frame: act on the end of the current track.
    pub fn tick(&mut self, decrypter: Option<&Decrypter>) {
        let Some(index) = self.index else {
            return;
        };
        let finished = self.player.as_ref().is_some_and(|player| player.empty());
        if !finished {
            return;
        }

        match self.mode {
            PlayMode::RepeatOne => {
                // Reuse the decoded samples instead of reading the file again.
                if self.current_samples.is_some() {
                    self.replay_current();
                } else if let Err(err) = self.play_index(index, decrypter) {
                    log::warn!("单曲循环失败：{err}");
                    self.stop_audio();
                }
            }
            PlayMode::RepeatAll => {
                let next = if index + 1 < self.playlist.len() {
                    index + 1
                } else {
                    0
                };
                if let Err(err) = self.play_index(next, decrypter) {
                    log::warn!("列表循环失败：{err}");
                    self.stop_audio();
                }
            }
            PlayMode::PlayOnce => {
                // Stay stopped at the end; ▶ replays this track.
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_modes_cycle() {
        assert_eq!(PlayMode::default(), PlayMode::RepeatAll);
        assert_eq!(PlayMode::RepeatAll.next(), PlayMode::RepeatOne);
        assert_eq!(PlayMode::RepeatOne.next(), PlayMode::PlayOnce);
        assert_eq!(PlayMode::PlayOnce.next(), PlayMode::RepeatAll);
    }

    #[test]
    fn recognises_playable_extensions() {
        assert!(is_audio_path(Path::new("a.ogg_")));
        assert!(is_audio_path(Path::new("a.RPGMVO")));
        assert!(is_audio_path(Path::new("a.ogg")));
        assert!(!is_audio_path(Path::new("a.png_")));
        assert!(!is_audio_path(Path::new("no_extension")));
    }

    #[test]
    fn collects_audio_files_sorted_by_name() {
        let dir = std::env::temp_dir().join(format!("rpgm-playlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b.ogg_", "A.rpgmvo", "notes.txt", "c.png_"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }

        let items = collect_playlist_in(&dir);
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["A.rpgmvo", "b.ogg_"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// End-to-end check of the playback path: encrypted sample → key → plain
    /// Ogg with a restored header → decodable by rodio.
    #[test]
    fn decrypts_and_decodes_the_sample_track() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../rpgm-enc/tests/test_data/test.ogg_");
        let Ok(raw) = std::fs::read(&sample) else {
            return; // sample not checked out: nothing to verify
        };

        let ext = FileExtension::from_str("ogg_").expect("known extension");
        let key = Decrypter::detect_key(&raw, ext).expect("sample key should be detectable");
        let decrypter = Decrypter::new(Some(key));
        let decrypted = decrypter.decrypt(&raw, ext).expect("decrypt");
        let restored = decrypter
            .restore_header(&decrypted, ext)
            .expect("restore header");

        assert!(restored.starts_with(b"OggS"), "restored header must be Ogg");

        let decoder =
            rodio::Decoder::try_from(std::io::Cursor::new(restored)).expect("decodable audio");
        let samples: Vec<f32> = decoder.collect();
        assert!(samples.len() > 1000, "should decode some audio");
    }
}
