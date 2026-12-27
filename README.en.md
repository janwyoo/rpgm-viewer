# RPGM Asset Viewer

[简体中文](README.md) · [English](README.en.md) · [Download for Windows](https://github.com/janwyoo/rpgm-viewer/releases/latest) · [Source](https://github.com/janwyoo/rpgm-viewer)

RPGM Asset Viewer is a Windows desktop application for browsing, previewing, and exporting RPG Maker MV/MZ assets. Images, audio, and video share one lightweight grid, with dedicated viewers, image-sequence playback, batch export, and a complete file-management interface.

## Features

### One unified asset grid

- Browse images, audio, and video in a folder as thumbnails. Audio tiles carry a music-note mark; video tiles show a real first-frame thumbnail with a play badge.
- Thumbnails keep their original size and spacing. The whole grid is centered horizontally, and its columns and position adapt automatically to the window width.
- A single click selects. A double-click opens the dedicated viewer. The context menu offers view, save, save as, batch save, loop playback, and select all.
- Select with Ctrl-click, a continuous range with Shift-click, everything with Alt+A, and clear the selection by clicking empty space.
- Thumbnail size is adjustable. Total item count and selected count are shown as plain text.

### Rubber-band selection

- Hold the left mouse button on empty grid space and drag to draw a translucent, brightly outlined selection rectangle. The selection changes only when you release, applying the final rectangle without disturbing the existing selection during the drag.
- Ctrl-drag toggles against the selection that existed when you pressed: unselected items inside the final rectangle become selected, previously selected items inside it are cleared, and baseline items outside it stay selected.
- Both the left and right whitespace can be used as the starting point. Dragging toward the top or bottom edge auto-scrolls smoothly, so assets outside the visible area can be selected too.

### Image viewing

- Double-click an image in the grid or open one from File Explorer to enter a distraction-free viewer.
- Zoom, pan, fit to window, or inspect at 1:1 original pixels. Transparent PNGs blend correctly over the active theme's background.
- Previous/next arrows appear at the left and right edges of an image; arrow keys also navigate siblings.
- The grid, dedicated image viewer, and image sequence all support a dark purple theme and a light theme.

### Image-sequence loop playback

- Select two or more images in the grid to play them in grid order. Frames are preloaded and cached before playback starts for smooth switching.
- Play/pause, step forward or backward, and toggle looping. Built-in FPS presets are 1, 2, 5, 10, 12, 15, 24, and 30.
- After the presets, type a custom FPS from 1 to 240. Valid values take effect immediately without confirmation. Invalid drafts never change the rate that is playing; leaving the field or pressing Enter restores the effective value, and out-of-range integers are clamped.
- Frame counter, transport buttons, presets, and the FPS input share the same height, spacing, and theme-aware colors, remaining readable on both dark and light backgrounds.
- Space toggles playback, Left/Right step through frames, and L toggles looping.

### Audio playback

- Plays common audio formats including OGG, M4A, MP3, WAV, and FLAC, and recognizes common encrypted audio extensions.
- The dedicated music screen provides a title, seekable progress bar, previous/next, play/pause, stop, volume, and mute.
- Choose repeat-one, repeat-all, or play-once. Browsing and selecting in the grid remain available when you return.

### Video playback

- Preview common video formats directly, with real first-frame thumbnails in the grid.
- The player includes a timeline, play/pause, stop, previous/next item, volume, and fullscreen.
- An open-source FFmpeg decoding component is built into the application. The finished Windows build is a single executable and needs no separate codec pack or runtime installation.

### Opening files and managing assets

- Open a file directly, pass a folder to browse it as a grid, or start the complete management interface with no arguments. Assets can also be dragged into the window.
- The included installer scripts can add “Open with RPGMViewer” context-menu entries for images, audio, and video in File Explorer.
- The full interface includes a file tree, thumbnails, search, logs, appearance settings, encryption settings, and tools for asset encryption, decryption, and key management.
- Move from the grid to the full interface in one click, or switch back from the full interface to the asset grid.

### Saving and exporting

- Save a single image as a regular PNG. Audio and video can be decrypted and exported in common original formats.
- Batch-save the current selection. Output formats and category folders are chosen automatically by media type, or you can pick the destination yourself.
- Export never overwrites an existing file with the same name and never modifies the original asset.
- Viewing, selection, and export share one selection state. Items selected by dragging can immediately be batch-saved or used for image loop playback.

### Toolbar and appearance

- The application uses a single top toolbar whose buttons adapt to the current mode, avoiding duplicates and unrelated actions.
- Switch between the dark purple theme and a lighter lavender theme in the default view or grid; the choice is remembered. Theme controls are hidden automatically in dedicated image and sequence viewers and restored on return.
- When space is tight, less-used actions move into a “More” menu instead of wrapping, overlapping, or truncating labels. Item and selection counts remain plain text.
- The welcome screen presents only a short heading, one sentence describing the app, and a prominent “Open Game Asset Folder” button.

## Supported formats

- **Images:** common formats such as PNG, JPG/JPEG, GIF, BMP, and WebP, plus RPG Maker encrypted image extensions.
- **Audio:** OGG, M4A, MP3, WAV, FLAC, and common encrypted audio extensions.
- **Video:** common video formats and encrypted video extensions. Actual decoding coverage depends on the embedded FFmpeg build.
- **Encrypted assets:** common RPG Maker MV/MZ encryption formats, plus detection and decryption of LQA1 AES-256-GCM containers.

Image and audio sources and runtime components remain subject to their respective licenses.

## Quick start

1. Download the Windows build from [Releases](https://github.com/janwyoo/rpgm-viewer/releases/latest) and run `RPGMViewer.exe`.
2. On the welcome screen, choose “Open Game Asset Folder”, or drag asset files or folders into the window.
3. Browse images, audio, and video together in the unified grid: single-click to select, double-click to view, right-click for media-specific actions.

```powershell
# Open one asset directly
.\RPGMViewer.exe "D:\Assets\Pictures\Title.png"

# Open a folder as a thumbnail grid
.\RPGMViewer.exe "D:\Assets\Pictures"

# Start the complete management interface
.\RPGMViewer.exe --full
```

## License

The project source is licensed under Apache-2.0; see [LICENSE](LICENSE). License information for the embedded FFmpeg component is provided in [FFmpeg-开源说明.txt](FFmpeg-开源说明.txt).
