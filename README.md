# RPGM 素材查看器

[简体中文](README.md) · [English](README.en.md) · [下载 Windows 版本](https://github.com/janwyoo/rpgm-viewer/releases/latest)

RPGM 素材查看器是一款用于浏览、播放和导出 RPG Maker MV/MZ 素材的桌面应用。它提供单文件查看、缩略图网格、图片导出、音频与视频播放，以及完整的文件管理界面。

## 功能

- **直接打开素材**：从文件管理器双击，或把文件路径传给程序；支持图片、音频和视频。
- **加密素材识别**：支持 RPG Maker MV/MZ 常见的 XOR 加密素材，并按文件头识别 LQA1 AES-256-GCM 容器。LQA1 密钥由用户在运行时从环境变量提供，不包含在源码或成品中。
- **图片查看**：同目录翻页、自然顺序排序、缩放、平移、适应窗口和原始像素显示。
- **网格浏览**：以缩略图查看文件夹内容，支持多选、连续选择、全选和导出所选图片。
- **音频播放**：播放 OGG、M4A、MP3、WAV、FLAC；提供目录播放列表、上一首/下一首、进度拖动、音量、静音、循环模式和全屏。
- **视频播放**：支持常见视频格式，提供目录播放列表、视频缩略图、时间轴、音量和全屏。FFmpeg 随程序内置，运行时无需额外安装。
- **完整管理界面**：文件树、缩略图、搜索、日志、密钥设置，以及 MV/MZ 素材加密、解密和密钥提取。
- **PNG 导出**：把支持的加密图片另存为普通 PNG；查看与导出不会改写源文件。
- **中文界面**：简体中文菜单、提示和文件名显示。

## 使用

Windows 版本解压后可直接运行 `RPGMViewer.exe`。

```powershell
# 直接查看单个文件
.\RPGMViewer.exe "D:\素材\Pictures\Title.png_"

# 打开文件夹网格
.\RPGMViewer.exe "D:\素材\Pictures"

# 启动完整管理界面
.\RPGMViewer.exe --full
```

没有参数时启动完整管理界面。可在应用内打开文件夹或切换到网格浏览。

### LQA1 密钥配置

需要打开 LQA1 素材时，在启动程序的 PowerShell 会话中设置 64 位十六进制密钥：

```powershell
$env:RPGMVIEWER_LQA1_KEY = '<64 个十六进制字符>'
.\RPGMViewer.exe "D:\素材\www\img\pictures\Title.png"
```

密钥不会写入源码、成品或日志。未设置密钥时，普通文件及标准 MV/MZ 素材仍可使用；LQA1 文件会提示缺少密钥。

### 图片操作

方向键或 PageUp/PageDown 翻页；滚轮缩放；按住鼠标左键拖动画面；双击在适应窗口与 1:1 显示间切换。网格支持 Ctrl 加选、Shift 连选和 Alt+A 全选。

### 音视频操作

播放器支持空格播放/暂停、方向键切换上一项或下一项、M 静音、F11 全屏。播放模式可在列表循环、单曲循环和单次播放间切换。

## 构建

源码使用 Rust workspace。Windows 构建需要 Rust stable（1.85 或更新版本）及 MSVC 工具链：

```powershell
cargo build --release -p rpgm-viewer
```

视频解码器通过编译期嵌入。构建输入 `ffmpeg.exe` 需放在源码根目录；完整源码 Release 压缩包包含该输入文件。成品运行时会按需把解码器写入用户缓存目录。

## 许可

项目源码使用 Apache-2.0，详见 [LICENSE](LICENSE)。随 Windows 成品提供的 FFmpeg 构建具有独立许可说明，详见 `FFmpeg-开源说明.txt`。


