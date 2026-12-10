# RPGM Viewer —— 汉化 · 双击查看分支

一个用来**查看、解密、加密 RPG Maker（MV / MZ）加密素材**的跨平台桌面工具。
本分支在原版基础上加了两件事：**像图片查看器一样双击就看图**，以及**完整的中文界面**。

![查看器模式](gitassets/viewer-mode.png)

> 本仓库是 [charl1e7/rpgm-viewer](https://github.com/charl1e7/rpgm-viewer) 的分支，
> 基于上游 `v1.0.0-beta4`（commit `380b2a8`）。原版是一个「先开软件 → 选文件夹 → 在文件树里翻」的
> 资源浏览器：功能很全，但只想看一眼某个 `.png_` 时太重。本分支补上了这个场景，并做了整体汉化。

---

## 这个分支做了什么

| 改动 | 说明 |
|---|---|
| **查看器模式** | 命令行接受文件路径；双击素材直接出图，不再需要打开文件夹、在文件树里找 |
| **网格模式** | 传入文件夹或顶部「网格浏览…」按钮，整窗平铺解密后的缩略图，单击任意一张即进入单图 |
| **目录内翻页** | 自动收集同目录下的可查看文件，按自然顺序（`img2` 在 `img10` 前）前后翻 |
| **纯图片界面** | 深色画布 + 悬浮工具条，隐藏文件树/菜单；缩放、平移、适应窗口、1:1 |
| **中文字体** | 自动加载系统 CJK 字体（等线 / 黑体 / 微软雅黑 / 宋体），中文文件名不再显示成方框 |
| **完整汉化** | 菜单、文件树、右键菜单、加密设置、界面设置、日志窗口、删除确认、错误提示全部中文 |
| **只读** | 查看器/网格模式不写盘，不修改游戏目录里的任何文件 |

原有功能全部保留：批量加解密、密钥提取、缩略图、搜索、音频播放、日志面板。

---

## 功能

- **双击看图**：`.png_`（MZ）、`.rpgmvp`（MV）直接双击即开；也支持普通 `png / jpg / gif / bmp / webp / tga / tif`
- **网格浏览**：传入文件夹（或顶部「网格浏览…」按钮），整窗平铺缩略图，像资源管理器的大图标视图；单击即看
- **自动识别密钥**：从文件头（PNG / Ogg）反推加密密钥，绝大多数游戏无需手动填
- **同目录浏览**：`←/→` 翻页，窗口标题与工具条显示 `文件名 + 序号/总数 + 缩放比例`
- **缩放平移**：滚轮/捏合以光标为中心缩放，拖动平移，双击在「适应窗口 / 1:1 原始像素」间切换
- **小图不放大**：小于窗口的素材按 100% 显示，避免像素图被拉糊
- **完整界面**：文件树 + 缩略图 + 搜索、批量加密/解密、密钥手动输入、音频播放、日志窗口
- **跨平台**：Windows / Linux / macOS（本分支主要在 Windows 上验证与打包）

---

## 安装与文件关联

### 方式一：免安装直接用

下载/构建 `rpgm-viewer.exe`（本仓库构建产物名为 `RPGMViewer.exe`），直接运行即可，无安装、无注册表写入、无后台服务。

### 方式二：注册「双击打开」（推荐）

窗口自带的 `安装.cmd` 会调用 `install-associations.ps1`，把 `.png_` 与 `.rpgmvp` 关联到本程序：

- 只写 `HKEY_CURRENT_USER\Software\Classes`，**不需要管理员权限**
- 不动系统级关联，也不影响 `.png` / `.jpg` 等普通图片的默认程序
- ProgID 为 `RPGMViewer.EncryptedImage`，图标取自同目录的 `viewer.ico`

卸载：运行 `卸载.cmd`，只移除本程序写入的键值，之后直接删掉文件夹即可。

> 若资源管理器仍弹「选择打开方式」：右键 → 打开方式 → 选择其他应用 → 选 `RPGMViewer.exe` → 勾选「始终使用」。

---

## 使用

### 查看器模式（默认，带文件参数时）

```bash
RPGMViewer.exe "D:\Games\MyGame\img\pictures\Title.png_"
```

| 操作 | 快捷键 / 鼠标 |
|---|---|
| 上一张 / 下一张 | `←` `→` `↑` `↓` `PageUp` `PageDown` `空格` |
| 缩放 | 滚轮 / 触控板捏合（以光标为中心） |
| 平移 | 按住左键拖动 |
| 适应窗口 ↔ 1:1 | 双击画面，或 `F`（适应窗口），或工具条「1:1」 |
| 关闭窗口 | `Esc` |
| 切到完整界面 | 工具条「完整界面」（以当前文件所在目录为根） |

打开音频文件（`.ogg_` / `.rpgmvo` / `.m4a_` / `.rpgmvm`）时，查看器会提示改用完整界面播放。

### 网格模式（folder 参数，或顶部「网格浏览…」按钮）

```bash
RPGMViewer.exe "D:\Games\MyGame\img\pictures"
```

![网格模式](gitassets/gallery-mode.png)

- 整窗平铺解密后的缩略图（默认 128 px 一列，自适应列数），底部显示文件名；
- **单击任意缩略图**进入单图；单图里按 `Esc` 或点「← 网格」回到网格；
- 缩略图在后台线程里解密生成，滚动到哪加载到哪，大目录不会卡界面。

| 操作 | 快捷键 / 鼠标 |
|---|---|
| 移动选中框 | `←` `→` `↑` `↓` |
| 选中一张 | 单击缩略图（再点一次同一张即打开） |
| 多选 | Ctrl + 单击（可反复增删） |
| 连选一段 | Shift + 单击 |
| 全选 | Alt+A（工具条也有「全选」按钮） |
| 打开选中项 | 双击缩略图，或 Enter |
| 另存所选 | 工具条「另存所选 (N)」→ 选目标文件夹，导出为 PNG |
| 调整缩略图大小 | `+` / `-`，或工具条「放大 / 缩小」 |
| 换文件夹 | 工具条「打开文件夹…」 |
| 关闭 | `Esc` |

### 完整界面（无参数启动，或加 `--full`）

```bash
RPGMViewer.exe            # 完整界面
RPGMViewer.exe --full     # 强制完整界面（即使带了文件参数）
```

![完整界面](gitassets/main-window.png)

- **顶部工具条**：打开文件夹… / 网格浏览 / 另存图片 / 批量另存 / 加密设置 / 界面设置 / 退出（平铺，无二级菜单）
- **网格浏览复用当前目录**：完整界面里已经打开文件夹时，点「网格浏览」直接进网格，不再弹选择框
- **另存图片**：把当前显示的图片解密后另存为 PNG（没打开图片时按钮置灰）
- **批量另存**：把当前文件夹里的图片全部解密另存为 PNG；后台线程执行，完成后弹结果窗口；不覆盖同名文件（自动加 (1)、(2)）
- **文件树**：单击图片查看，单击音频播放，右键可「提取密钥 / 加密 / 解密 / 删除」
- **加密设置**：手动输入 16 字节 HEX 密钥、选择 MV / MZ、设置加解密输出目录
- **界面设置**：缩略图开关与尺寸、缓存刷新间隔、界面缩放、字号、日志窗口、**启动时是否恢复上次打开的文件夹**

### 关于历史记录（默认不留痕）

「界面设置」里的 **启动时恢复上次打开的文件夹** 默认**不勾选**：

- 每次启动都是空白状态，不会自动打开上次的目录、不会恢复上次查看的图片或搜索词；
- 关闭时也不会把目录路径、密钥等内容写进状态文件——配置文件里只留界面偏好（缩放、字号、缩略图设置）；
- 需要「断点续看」时勾选它，之后启动会恢复上次的文件夹（完整界面模式下）。

---

## 与上游的技术差异

| 文件 | 改动 |
|---|---|
| `src/main.rs` | 解析命令行参数：文件 → 查看器模式；文件夹 → 网格模式；无参数 → 完整界面；`--full` 强制完整界面 |
| `src/app.rs` | 新增 `open_viewer()`；查看器模式下提前返回，不渲染文件树/菜单/音频栏；新增「切回完整界面」 |
| `src/components/viewer/` | **新增模块**：网格/单图两种界面、同目录文件收集与自然排序、后台缩略图线程、逐文件密钥检测 + 解密 + 解码、缩放/平移/翻页 |
| `src/theme.rs` | 启动时加载系统 CJK 字体作为 egui 的兜底字体 |
| 各 `components/*/ui.rs` | 76 处面向用户的字符串汉化（界面文案 + 错误提示；日志正文保留英文便于搜报错） |
| `rpgm-viewer/rust-toolchain` | 去掉 wasm 目标与额外组件，避免本地构建时下载无关工具链 |
| `build.rs` + `assets/app.ico` | 用 Windows SDK 的 `rc.exe` 把图标编进 exe 资源（不引入额外 crate），资源管理器与任务栏显示自定义图标 |

设计取舍：

- **逐文件检测密钥**，而不是先扫描整个游戏目录，这样双击任何一个素材都能独立工作；
- **不写盘**：查看器模式只读，加解密只在完整界面里由用户主动触发；
- **不放大**：小图按原尺寸显示，需要放大时用户自己滚轮；
- **不做单实例**：每次双击开新窗口，便于并排比较多个素材。

---

## 从源码构建

### 前置

- Rust **1.85+**（`edition = "2024"`）
- Windows 下需要 MSVC 工具链 + Windows SDK（`x86_64-pc-windows-msvc`）

### 常规构建

```bash
git clone https://github.com/charl1e7/rpgm-viewer.git
cd rpgm-viewer
cargo build --release
# 产物：target/release/rpgm-viewer.exe
```

### 离线 / 受限网络构建

本分支的开发环境里 Windows schannel TLS 不可用，`cargo` 无法直接访问 crates.io，因此改用「本地 vendor + 离线编译」：

```bash
# 1) 按 Cargo.lock 并行下载并解包全部依赖（Python 3，走 OpenSSL）
python ../tools/vendor.py

# 2) .cargo/config.toml 把 crates-io 替换为本地目录源
#    [source.crates-io] replace-with = "vendored"
#    [source.vendored] directory = "<workspace>/.cargo-vendor"

# 3) 编译（自动导入 vcvars64 环境）
powershell -File ../tools/build.ps1
```

`tools/vendor.py`、`tools/build.ps1` 属于本地辅助脚本，不在本仓库内。

---

## 目录结构

```
.
├── Cargo.toml            # workspace：rpgm-viewer / rpgm-enc / egui_logger
├── rpgm-enc/             # 加解密库：MV/MZ、PNG/Ogg/M4A、密钥推导
├── rpgm-viewer/          # 主程序（Rust + egui）
│   ├── assets/       # 图标：app.ico（exe 资源）、icon-256.png（窗口图标）
│   ├── build.rs      # 把 app.ico 编进 exe（rc.exe，缺失时自动跳过）
│   └── src/
│       ├── main.rs       # 入口与命令行参数
│       ├── app.rs        # 应用状态与两种界面模式的切换
│       ├── theme.rs      # 主题 + CJK 字体加载
│       └── components/
│           ├── viewer/   # 本分支新增：单文件查看器
│           ├── file_browser/  crypt_manager/  crypt_settings/
│           ├── image_viewer/  audio/  logger/  ui_settings/
├── egui_logger/          # 日志窗口组件（含汉化）
├── gitassets/            # 截图
├── README.upstream.md    # 上游原始 README（留存备查）
└── LICENSE               # Apache-2.0
```

---

## 已知限制

1. **自定义加密参数**：少数游戏改过 RPGM 文件头的长度/签名，自动识别会失败。此时用完整界面 →「加密设置」手动填 16 字节 HEX 密钥。
2. **每份文件一个窗口**：没有做单实例复用。
3. **音频不注册关联**：`.ogg_` 等音频扩展名不接管，避免抢占现有播放器。
4. **未代码签名**：首次运行可能被 SmartScreen 提示「未知发布者」。
5. **日志正文为英文**：界面是中文，但日志消息本身保持英文，方便对照上游与报错关键字。

---

## 常见问题

**双击后没反应 / 打开的是别的程序？**
先运行一次「卸载.cmd」再运行「安装.cmd」；或右键 → 打开方式 → 选择其他应用 → 勾选「始终使用」。

**提示「未能从文件头识别出加密密钥」？**
该游戏改了加密参数。用完整界面 →「加密设置」手动输入密钥；密钥也可以从同目录另一个能识别的 `.png_` 里右键「提取密钥」得到。

**能看图，但翻页时没有包含某个文件？**
查看器只收集图片与音频扩展名；`.rpgmvo` / `.rpgmvm` 等音频虽然会列出来，但只会提示改用完整界面播放。

**卸载后怎么彻底清理？**
`卸载.cmd` 已移除注册表项；程序本身不写系统目录、不装服务、不设开机启动，删掉文件夹即干净。

---

## 许可证与致谢

- 本项目沿用上游 **Apache License 2.0**（见 `LICENSE`）。
- 上游项目：[charl1e7/rpgm-viewer](https://github.com/charl1e7/rpgm-viewer)（原作者的 Rust + egui 实现，以及 `rpgm-enc` 加解密库）。
- 思路参考：Petschko 的 RPG-Maker-MV-Decrypter。
- 本分支的查看器模式、中文字体与界面汉化为新增改动，同样以 Apache-2.0 发布。

> ⚠️ 请只对你**合法拥有**的游戏资源使用本工具（例如查看自己购买的游戏素材、制作汉化补丁）。
> 解密后的商业素材版权归原游戏作者所有，再分发有法律风险。

---

## English summary

A cross-platform desktop viewer/decrypter for RPG Maker MV/MZ encrypted assets
(`.png_`, `.rpgmvp`, `.ogg_`, `.rpgmvo`, `.m4a_`, `.rpgmvm`), forked from
[charl1e7/rpgm-viewer](https://github.com/charl1e7/rpgm-viewer) (Apache-2.0).

This fork adds: **double-click-to-view mode** (open a single asset straight from
Explorer, browse sibling files with arrow keys, zoom/pan, never upscales small
sprites), **automatic CJK font loading**, and a **full Simplified Chinese UI**.
The original browser UI (batch encrypt/decrypt, key extraction, thumbnails,
search, audio playback, log panel) is unchanged apart from localization.

Build with `cargo build --release` (Rust 1.85+, edition 2024).
