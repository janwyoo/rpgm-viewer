# RPGM Asset Viewer

[简体中文](README.md) · [English](README.en.md) · [Download for Windows](https://github.com/janwyoo/rpgm-viewer/releases/latest)

RPGM Asset Viewer is a desktop application for browsing, playing, and exporting RPG Maker MV/MZ assets. It combines direct file viewing, thumbnail grids, image export, audio and video playback, and a full file management interface.

## Features

- **Open files directly:** launch a file from Explorer or pass its path to the application. Images, audio, and video are supported.
- **Encrypted asset detection:** handles common RPG Maker MV/MZ XOR-encrypted assets and detects LQA1 AES-256-GCM containers by their file header. Users provide the LQA1 key at runtime through an environment variable; it is not included in the source or executable.
- **Image viewer:** browse sibling files in natural order, zoom and pan, fit the image to the window, or view it at original size.
- **Thumbnail grid:** browse folder contents as thumbnails with multi-select, range selection, select all, and export for selected images.
- **Audio player:** play OGG, M4A, MP3, WAV, and FLAC with a folder playlist, previous/next, seeking, volume, mute, repeat modes, and fullscreen.
- **Video player:** play common video formats with a folder playlist, video thumbnails, timeline, volume, and fullscreen. FFmpeg is bundled into the application, so no separate runtime installation is needed.
- **Full management interface:** file tree, thumbnails, search, logs, key settings, and MV/MZ encryption, decryption, and key extraction.
- **PNG export:** save supported encrypted images as regular PNG files. Viewing and exporting do not modify the source files.
- **Chinese interface:** Simplified Chinese menus, messages, and filename rendering.

## Usage

The Windows release can be unpacked and launched as `RPGMViewer.exe`.

```powershell
# View one file
.\RPGMViewer.exe "D:\Assets\Pictures\Title.png_"

# Open a folder in the thumbnail grid
.\RPGMViewer.exe "D:\Assets\Pictures"

# Launch the full management interface
.\RPGMViewer.exe --full
```

With no arguments, the full management interface opens. Choose a folder or switch to grid mode from within the application.

### LQA1 key configuration

To open LQA1 assets, set the 64-character hexadecimal key in the PowerShell session that launches the application:

```powershell
$env:RPGMVIEWER_LQA1_KEY = '<64 hexadecimal characters>'
.\RPGMViewer.exe "D:\Assets\www\img\pictures\Title.png"
```

The key is not stored in the source, executable, or logs. Without it, ordinary files and standard MV/MZ assets remain available; LQA1 files report that a key is required.

### Image controls

Use the arrow keys or PageUp/PageDown to navigate, the mouse wheel to zoom, and left-button drag to pan. Double-click to switch between fit-to-window and 1:1 display. The grid supports Ctrl-click, Shift-click, and Alt+A to select all.

### Audio and video controls

Use Space to play or pause, the arrow keys to move to the previous or next item, M to mute, and F11 for fullscreen. Playback can repeat the list, repeat one item, or play once.

## Build

The source uses a Rust workspace. A Windows build requires stable Rust (1.85 or newer) and the MSVC toolchain:

```powershell
cargo build --release -p rpgm-viewer
```

The video decoder is embedded at compile time. Place the build input `ffmpeg.exe` in the source root; the full source Release archive includes this file. At runtime, the application writes the decoder to the user cache directory when needed.

## License

The project source is licensed under Apache-2.0; see [LICENSE](LICENSE). The FFmpeg build included with the Windows release has separate license terms, documented in `FFmpeg-开源说明.txt`.


