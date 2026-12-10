"""Localize the rpgm-viewer UI to Simplified Chinese.

Every replacement is an exact literal (usually the whole widget call) and the
script aborts unless the expected number of occurrences is found, so log
format strings and identifier-like literals are never touched by accident.
"""

import io
import sys

ROOT = r"C:\Users\easya\Documents\deepseek-harness\default-workspace\rpgm-viewer-src\rpgm-viewer\src"

EDITS = [
    # ---- app.rs ----------------------------------------------------------
    ("app.rs", 'ui.menu_button("Menu"', 'ui.menu_button("菜单"', 1),
    ("app.rs", 'ui.button("Open Folder...")', 'ui.button("打开文件夹…")', 1),
    ("app.rs", 'ui.button("Crypt Settings")', 'ui.button("加密设置")', 1),
    ("app.rs", 'ui.button("UI Settings")', 'ui.button("界面设置")', 1),
    ("app.rs", 'ui.button("Exit")', 'ui.button("退出")', 1),
    ("app.rs", 'egui::Window::new("Log")', 'egui::Window::new("日志")', 1),

    # ---- image_viewer/ui.rs ---------------------------------------------
    ("components/image_viewer/ui.rs", 'ui.heading("Welcome to Image Viewer")',
     'ui.heading("欢迎使用 RPGM 素材查看器")', 1),
    ("components/image_viewer/ui.rs", 'ui.button("📁 Open Folder...")',
     'ui.button("📁 打开文件夹…")', 1),
    ("components/image_viewer/ui.rs", 'ui.button("🖼 Open Image...")',
     'ui.button("🖼 打开图片…")', 1),
    ("components/image_viewer/ui.rs", '"Images",', '"图片文件",', 1),

    # ---- file_browser/ui.rs ---------------------------------------------
    ("components/file_browser/ui.rs", 'ui.heading("Files")', 'ui.heading("文件")', 1),
    ("components/file_browser/ui.rs", 'format!("{} results"', 'format!("{} 个结果"', 1),
    ("components/file_browser/ui.rs", 'ui.button("Extract Key...")', 'ui.button("提取密钥…")', 1),
    ("components/file_browser/ui.rs", 'ui.button("Encrypt All Files")', 'ui.button("加密全部文件")', 1),
    ("components/file_browser/ui.rs", 'ui.button("Decrypt All Files")', 'ui.button("解密全部文件")', 1),
    ("components/file_browser/ui.rs", 'ui.button("🗑 Delete")', 'ui.button("🗑 删除")', 2),
    ("components/file_browser/ui.rs", 'ui.button("Extract Key")', 'ui.button("提取密钥")', 1),
    ("components/file_browser/ui.rs", 'ui.button("Decrypt")', 'ui.button("解密")', 1),
    ("components/file_browser/ui.rs", 'ui.button("Encrypt")', 'ui.button("加密")', 1),
    ("components/file_browser/ui.rs", 'egui::Window::new("Confirm Delete")',
     'egui::Window::new("确认删除")', 1),
    ("components/file_browser/ui.rs", 'ui.heading("⚠️Warning")', 'ui.heading("⚠️ 警告")', 1),
    ("components/file_browser/ui.rs", '"Are you sure you want to delete {}?",',
     '"确定要删除{}吗？",', 1),
    ("components/file_browser/ui.rs", '"this folder"', '"此文件夹"', 1),
    ("components/file_browser/ui.rs", '"this file"', '"此文件"', 1),
    ("components/file_browser/ui.rs", 'ui.button("Cancel")', 'ui.button("取消")', 1),
    ("components/file_browser/ui.rs", 'ui.button("Delete")', 'ui.button("删除")', 1),

    # ---- crypt_settings/ui.rs -------------------------------------------
    ("components/crypt_settings/ui.rs", 'egui::Window::new("Crypt Settings")',
     'egui::Window::new("加密设置")', 1),
    ("components/crypt_settings/ui.rs", 'ui.label("Encryption Key (HEX):")',
     'ui.label("加密密钥（HEX）：")', 1),
    ("components/crypt_settings/ui.rs", 'ui.label("RPG Maker Version:")',
     'ui.label("RPG Maker 版本：")', 1),
    ("components/crypt_settings/ui.rs", 'ui.label("Decrypt Path:")',
     'ui.label("解密输出路径：")', 1),
    ("components/crypt_settings/ui.rs", 'ui.label("Crypt Path:")',
     'ui.label("加密输出路径：")', 1),
    ("components/crypt_settings/ui.rs", 'ui.button("Browse...")', 'ui.button("浏览…")', 2),
    ("components/crypt_settings/ui.rs", 'ui.button("Reset Directory")',
     'ui.button("重置为根目录")', 1),

    # ---- ui_settings/ui.rs ----------------------------------------------
    ("components/ui_settings/ui.rs", 'egui::Window::new("UI Settings")',
     'egui::Window::new("界面设置")', 1),
    ("components/ui_settings/ui.rs", '"Show Thumbnails")', '"显示缩略图")', 1),
    ("components/ui_settings/ui.rs", '.text("Thumbnail Size")', '.text("缩略图尺寸")', 1),
    ("components/ui_settings/ui.rs", 'ui.collapsing("Thumbnail Cache Settings"',
     'ui.collapsing("缩略图缓存设置"', 1),
    ("components/ui_settings/ui.rs", '.text("Thumbnail Resolution")',
     '.text("缩略图分辨率")', 1),
    ("components/ui_settings/ui.rs", '.text("Cache Update Interval (sec)")',
     '.text("缓存刷新间隔（秒）")', 1),
    ("components/ui_settings/ui.rs", 'ui.button("Clear Thumbnail Cache")',
     'ui.button("清空缩略图缓存")', 1),
    ("components/ui_settings/ui.rs", '.text("UI Scale")', '.text("界面缩放")', 1),
    ("components/ui_settings/ui.rs", '.text("Font Size")', '.text("字号")', 1),
    ("components/ui_settings/ui.rs", '"Show Logger")', '"显示日志窗口")', 1),

    # ---- audio -----------------------------------------------------------
    ("components/audio/ui.rs", '.text("Volume")', '.text("音量")', 1),
    ("components/audio/mod.rs",
     '"No audio output device available. Please grant audio permissions."',
     '"没有可用的音频输出设备，请授予音频权限。"', 1),

    # ---- logger/ui.rs ----------------------------------------------------
    ("components/logger/ui.rs", '"Something went wrong loading the log"',
     '"日志加载失败"', 1),
    ("components/logger/ui.rs", 'ui.button("Clear")', 'ui.button("清空")', 1),
    ("components/logger/ui.rs", 'ui.menu_button("Log Levels"', 'ui.menu_button("日志级别"', 1),
    ("components/logger/ui.rs", 'ui.menu_button("Categories"', 'ui.menu_button("分类"', 1),
    ("components/logger/ui.rs", 'ui.button("Select All")', 'ui.button("全选")', 1),
    ("components/logger/ui.rs", 'ui.button("Unselect All")', 'ui.button("全不选")', 1),
    ("components/logger/ui.rs", 'ui.menu_button("Time"', 'ui.menu_button("时间"', 1),
    ("components/logger/ui.rs", '"Local Time",', '"本地时间",', 1),
    ("components/logger/ui.rs", '"Since Start",', '"距启动",', 1),
    ("components/logger/ui.rs", 'TimeFormat::Hide, "Hide"', 'TimeFormat::Hide, "隐藏"', 1),
    ("components/logger/ui.rs", '"Seconds",', '"秒",', 1),
    ("components/logger/ui.rs", '"Milliseconds",', '"毫秒",', 1),
    ("components/logger/ui.rs", 'ui.label("Search: ")', 'ui.label("搜索：")', 1),
    ("components/logger/ui.rs", '.on_hover_text("Case sensitive")',
     '.on_hover_text("区分大小写")', 1),
    ("components/logger/ui.rs", '.on_hover_text("Use regex")', '.on_hover_text("使用正则")', 1),
    ("components/logger/ui.rs", 'ui.label("Max Log output")', 'ui.label("最大日志条数")', 1),
    ("components/logger/ui.rs", 'ui.button("Copy")', 'ui.button("复制")', 2),
    ("components/logger/ui.rs", 'format!("Log size: {}"', 'format!("日志条数：{}"', 1),
    ("components/logger/ui.rs", 'format!("Displayed: {}"', 'format!("已显示：{}"', 1),

    # ---- error messages that surface in the log panel --------------------
    ("components/crypt_manager/mod.rs", '.ok_or("Unknown file extension")',
     '.ok_or("未知的文件扩展名")', 5),
    ("components/crypt_manager/mod.rs", '.ok_or("No encryption key set")',
     '.ok_or("尚未设置加密密钥")', 3),
    ("components/crypt_manager/mod.rs", '.ok_or("No decryption key set")',
     '.ok_or("尚未设置解密密钥")', 2),
    ("components/crypt_manager/mod.rs", '.ok_or("No root folder set")',
     '.ok_or("尚未选择根目录")', 2),
    ("components/crypt_manager/mod.rs", '.ok_or("No settings set")',
     '.ok_or("尚未初始化设置")', 2),
    ("components/crypt_manager/mod.rs", '"File is not encrypted".to_string()',
     '"该文件没有加密".to_string()', 1),
    ("components/crypt_manager/mod.rs", 'format!("Failed to encrypt {}: {}", entry.path.display(), e)',
     'format!("加密 {} 失败：{}", entry.path.display(), e)', 1),
    ("components/crypt_manager/mod.rs", 'format!("Failed to decrypt {}: {}", entry.path.display(), e)',
     'format!("解密 {} 失败：{}", entry.path.display(), e)', 1),
    ("components/crypt_manager/mod.rs", 'format!("Decryption failed: {}", e)',
     'format!("解密失败：{}", e)', 3),
    ("components/crypt_manager/mod.rs", 'format!("Header restoration failed: {}", e)',
     'format!("文件头还原失败：{}", e)', 2),
    ("components/crypt_manager/mod.rs", 'format!("Failed to create directories: {}", e)',
     'format!("创建目录失败：{}", e)', 2),
    ("components/crypt_manager/mod.rs", 'format!("Failed to get relative path: {}", e)',
     'format!("获取相对路径失败：{}", e)', 2),
]


def main():
    cache = {}
    problems = []

    for relpath, old, new, expected in EDITS:
        if relpath not in cache:
            with io.open(ROOT + "\\" + relpath.replace("/", "\\"), "r", encoding="utf-8", newline="") as fh:
                cache[relpath] = fh.read()
        text = cache[relpath]
        found = text.count(old)
        if found != expected:
            problems.append("%s: %r found %d, expected %d" % (relpath, old, found, expected))
            continue
        cache[relpath] = text.replace(old, new)

    if problems:
        print("ABORTED, no files written:")
        for problem in problems:
            print("  " + problem)
        return 1

    for relpath, text in cache.items():
        path = ROOT + "\\" + relpath.replace("/", "\\")
        with io.open(path, "w", encoding="utf-8", newline="") as fh:
            fh.write(text)
        print("updated %s" % relpath)
    print("done: %d replacements across %d files" % (len(EDITS), len(cache)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
