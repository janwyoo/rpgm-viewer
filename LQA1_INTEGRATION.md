# LQA1 asset support

RPGM Asset Viewer can identify supported LQA1 containers from the `LQA1` file signature and decode them through its AES-256-GCM backend. The key is supplied at runtime through `RPGMVIEWER_LQA1_KEY`; it is not embedded in the source or executable. The same asset-loading path is used by the single-file viewer, thumbnail grid, audio player, video player, and image export.

## Behavior

- Detection uses the container signature, so supported LQA1 content does not depend on its file extension.
- Decryption and authentication happen in memory. The original file is not rewritten.
- Path-aware authentication uses the asset's relative path. Keep the expected `www/img`, `www/audio`, or `www/movies` directory structure and original filenames when opening these assets.
- Images can be exported as standard PNG files. Audio and video are passed to their respective playback components after decryption.
- Standard RPG Maker MV/MZ XOR handling remains available alongside LQA1 support.

Set `RPGMVIEWER_LQA1_KEY` to exactly 64 hexadecimal characters in the environment of the process that launches the application. The viewer does not save the key to its configuration or logs.

## Application integration

The shared media decoding entry point is `rpgm-viewer/src/components/asset_io.rs`. It selects the LQA1 backend from the file signature and otherwise uses the standard RPG Maker decoder or returns ordinary media bytes. The viewer, grid thumbnail worker, audio player, video player, and image export all use this path.

The LQA1 backend is implemented in `rpgm-enc/src/lqa1.rs`. It authenticates the AES-GCM tag before returning plaintext and derives path-associated data from the asset location.


