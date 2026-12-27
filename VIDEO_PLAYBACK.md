# Video playback

RPGM Asset Viewer includes video playback in the full interface and in the file-opening workflow. It supports common formats including WebM, MP4, M4V, MOV, MKV, and AVI.

## Player features

- Previous and next navigation through the current folder's video playlist.
- Seekable timeline, volume control, mute, and fullscreen playback.
- Video items in the file tree and thumbnails in grid browsing.
- LQA1 container decoding through the shared media loader.
- Optional audio playback from video files.

## Runtime decoder

The Windows application embeds an FFmpeg executable during compilation. When video playback is first requested, the application materializes that decoder in the user cache and reuses it for later playback. The decoder runs as a hidden child process; media is supplied through pipes and frame data is returned to the application. The application does not need a separately installed FFmpeg runtime.

The source build requires the matching `ffmpeg.exe` input in the workspace root. The source Release archive includes it. See `FFmpeg-开源说明.txt` for the decoder build's origin and license terms.


