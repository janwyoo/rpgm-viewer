#Requires -Version 5.1
<#
    RPGMViewer - Explorer 打开方式 / 右键“用 RPGMViewer 打开” 安装脚本

    只写 HKCU（当前用户），不需要管理员。支持图片、音频、视频及加密扩展名。

    安装：
        powershell -ExecutionPolicy Bypass -File install-associations.ps1
        （或双击 安装.cmd；也可 -ExePath 指定成品 RPGMViewer.exe）

    安装后：
      · 右键任意支持的图片/音频/视频 -> “用 RPGMViewer 打开”（Windows 11 若折叠，点“显示更多选项”）。
      · 右键文件夹 -> “用 RPGMViewer 打开此文件夹”。
      · RPGMViewer 出现在“打开方式”应用列表，并注册到 Windows 设置的应用列表中。
      · .png_/.rpgmvp/.ogg_/.rpgmvo/.m4a_/.rpgmvm 这类没有公共默认程序的专用加密后缀，
        直接关联到 RPGMViewer。
      · 普通 .png/.ogg/.webm 等是 Windows 受保护的用户默认程序；本脚本不篡改已选的默认应用，
        只添加“用 RPGMViewer 打开”和 Open With 入口。确实要双击默认改用它，可在
        Windows 设置 -> 应用 -> 默认应用 -> RPGMViewer 中选择，或“打开方式->始终”。

    参数：
      -SetPlainDefaults   仅对当前没有 UserChoice、也没有既有默认程序的普通媒体后缀写入默认值。
                          已有默认程序/受保护的选择不会被覆盖。
      -Uninstall          移除本脚本新增的 ProgID、右键菜单、打开方式、能力注册及我们设的默认值。
#>
[CmdletBinding()]
param(
    [string]$ExePath,
    [string]$IconPath,
    [switch]$SetPlainDefaults,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$ClassRoot = 'HKCU:\Software\Classes'
$SettingsRoot = 'HKCU:\Software\RPGMViewer'
$MediaProgId = 'RPGMViewer.MediaFile'
$EncryptedProgId = 'RPGMViewer.EncryptedImage'
$AppKey = Join-Path $ClassRoot 'Applications\RPGMViewer.exe'
$ContextVerb = 'RPGMViewer.Open'

# Full-UI-aware command: all three kinds recognise the clicked file's folder.
# Video -> right-hand player; audio -> music interface; image -> current picture in full UI.
$ArgumentSuffix = '--full "%1"'

$PlainExtensions = @(
    '.png', '.jpg', '.jpeg', '.gif', '.bmp', '.webp',
    '.ogg', '.m4a', '.mp3', '.wav', '.flac',
    '.webm', '.mp4', '.m4v', '.mov', '.mkv', '.avi'
)
$EncryptedExtensions = @('.png_', '.rpgmvp', '.ogg_', '.rpgmvo', '.m4a_', '.rpgmvm')
$AllExtensions = @($PlainExtensions + $EncryptedExtensions)

function Invoke-ShellRefresh {
    try {
        if (-not ('RpgmViewer.Shell32' -as [type])) {
            Add-Type -Namespace RpgmViewer -Name Shell32 -MemberDefinition @'
[DllImport("shell32.dll", CharSet = CharSet.Auto, SetLastError = true)]
public static extern void SHChangeNotify(int eventId, int flags, IntPtr item1, IntPtr item2);
'@ -ErrorAction Stop
        }
        [RpgmViewer.Shell32]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
    } catch {
        try { & ie4uinit.exe -show } catch { }
    }
}

function Remove-KeyIfPresent([string]$literalPath) {
    if (Test-Path -LiteralPath $literalPath) {
        Remove-Item -LiteralPath $literalPath -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Remove-OurValues {
    foreach ($ext in $AllExtensions) {
        $extKey = Join-Path $ClassRoot $ext
        $ctxKey = Join-Path $extKey ("shell\$ContextVerb")
        Remove-KeyIfPresent $ctxKey
        $openWith = Join-Path $extKey 'OpenWithProgids'
        foreach ($id in @($MediaProgId, $EncryptedProgId)) {
            Remove-ItemProperty -LiteralPath $openWith -Name $id -ErrorAction SilentlyContinue
        }
        $current = (Get-ItemProperty -LiteralPath $extKey -Name '(default)' -ErrorAction SilentlyContinue).'(default)'
        if ($current -eq $MediaProgId -or $current -eq $EncryptedProgId) {
            Remove-ItemProperty -LiteralPath $extKey -Name '(default)' -ErrorAction SilentlyContinue
        }
    }
    Remove-KeyIfPresent (Join-Path $ClassRoot "Directory\shell\$ContextVerb")
    foreach ($id in @($MediaProgId, $EncryptedProgId)) {
        Remove-KeyIfPresent (Join-Path $ClassRoot $id)
    }
    Remove-KeyIfPresent $AppKey
    Remove-KeyIfPresent $SettingsRoot
    $ra = Join-Path $ClassRoot 'RegisteredApplications'
    if (Test-Path -LiteralPath $ra) {
        Remove-ItemProperty -LiteralPath $ra -Name 'RPGMViewer' -ErrorAction SilentlyContinue
    }
}

if ($Uninstall) {
    Remove-OurValues
    Invoke-ShellRefresh
    Write-Host '已移除 RPGMViewer 新增的右键菜单、打开方式、ProgID 和能力注册。' -ForegroundColor Green
    Write-Host 'Windows 可能仍显示缓存过的“选择打开方式”历史，重启资源管理器或重新登录后刷新。'
    return
}

# ------------------------------------------------------------------ install
if (-not $ExePath) {
    $candidates = @(
        (Join-Path $PSScriptRoot 'RPGMViewer.exe'),
        (Join-Path $PSScriptRoot '成品\RPGMViewer.exe')
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c) { $ExePath = $c; break }
    }
}
if (-not $ExePath -or -not (Test-Path -LiteralPath $ExePath)) {
    throw '找不到 RPGMViewer.exe。请把本脚本放在源码根目录或成品目录的上一级，或用 -ExePath 指定最终成品。'
}
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not $IconPath) {
    $iconCandidate = Join-Path $PSScriptRoot 'viewer.ico'
    if (Test-Path -LiteralPath $iconCandidate) { $IconPath = $iconCandidate }
}
if ($IconPath -and (Test-Path -LiteralPath $IconPath)) {
    $IconValue = '"' + (Resolve-Path -LiteralPath $IconPath).Path + '"'
} else {
    $IconValue = '"' + $ExePath + '",0'
}
$Command = '"' + $ExePath + '" ' + $ArgumentSuffix

function New-ProgId([string]$id, [string]$friendlyName) {
    $progKey = Join-Path $ClassRoot $id
    New-Item -Path (Join-Path $progKey 'shell\open\command') -Force | Out-Null
    New-Item -Path (Join-Path $progKey 'DefaultIcon') -Force | Out-Null
    Set-ItemProperty -LiteralPath $progKey -Name '(default)' -Value $friendlyName
    Set-ItemProperty -LiteralPath (Join-Path $progKey 'DefaultIcon') -Name '(default)' -Value $IconValue
    Set-ItemProperty -LiteralPath (Join-Path $progKey 'shell\open\command') -Name '(default)' -Value $Command
}

function Add-OpenWith([string]$ext, [string]$id) {
    $openWith = Join-Path (Join-Path $ClassRoot $ext) 'OpenWithProgids'
    New-Item -Path $openWith -Force | Out-Null
    New-ItemProperty -LiteralPath $openWith -Name $id -PropertyType String -Value '' -Force | Out-Null
}

function Add-FileContext([string]$ext) {
    $ctx = Join-Path $ClassRoot ("SystemFileAssociations\$ext\shell\$ContextVerb")
    New-Item -Path (Join-Path $ctx 'command') -Force | Out-Null
    Set-ItemProperty -LiteralPath $ctx -Name '(default)' -Value '用 RPGMViewer 打开'
    Set-ItemProperty -LiteralPath $ctx -Name 'MUIVerb' -Value '用 RPGMViewer 打开'
    Set-ItemProperty -LiteralPath $ctx -Name 'Icon' -Value $IconValue
    Set-ItemProperty -LiteralPath (Join-Path $ctx 'command') -Name '(default)' -Value $Command
}

# A media ProgID for ordinary files: available from "Open with" without taking over defaults.
New-ProgId $MediaProgId 'RPGMViewer 媒体素材'
# Existing ProgID name kept for compatibility; now covers encrypted images, audio and video.
New-ProgId $EncryptedProgId 'RPGM 加密素材 (RPGMViewer)'

foreach ($ext in $PlainExtensions) {
    Add-OpenWith $ext $MediaProgId
    Add-FileContext $ext
}

$plainSkippedDefault = @()
foreach ($ext in $PlainExtensions) {
    if ($SetPlainDefaults) {
        $extKey = Join-Path $ClassRoot $ext
        $uc = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\$ext\UserChoice"
        $current = (Get-ItemProperty -LiteralPath $extKey -Name '(default)' -ErrorAction SilentlyContinue).'(default)'
        if ((Test-Path -LiteralPath $uc) -or ($current -and $current -ne $MediaProgId)) {
            $plainSkippedDefault += $ext
        } else {
            New-Item -Path $extKey -Force | Out-Null
            Set-ItemProperty -LiteralPath $extKey -Name '(default)' -Value 'RPGMViewer.MediaFile'
        }
    }
}

foreach ($ext in $EncryptedExtensions) {
    $extKey = Join-Path $ClassRoot $ext
    New-Item -Path $extKey -Force | Out-Null
    Set-ItemProperty -LiteralPath $extKey -Name '(default)' -Value $EncryptedProgId
    Add-OpenWith $ext $EncryptedProgId
    Add-FileContext $ext
}

# Register RPGMViewer as an Open With application for all supported types.
New-Item -Path (Join-Path $AppKey 'shell\open\command') -Force | Out-Null
Set-ItemProperty -LiteralPath (Join-Path $AppKey 'shell\open\command') -Name '(default)' -Value $Command
Set-ItemProperty -LiteralPath $AppKey -Name 'ApplicationName' -Value 'RPGMViewer'
Set-ItemProperty -LiteralPath $AppKey -Name 'ApplicationDescription' -Value 'RPGMViewer 图片 / 音频 / LQA1 视频素材查看器'
Set-ItemProperty -LiteralPath $AppKey -Name 'ApplicationIcon' -Value $IconValue
$supported = Join-Path $AppKey 'SupportedTypes'
New-Item -Path $supported -Force | Out-Null
foreach ($ext in $AllExtensions) {
    New-ItemProperty -LiteralPath $supported -Name $ext -PropertyType String -Value '' -Force | Out-Null
}

# Folder context menu: opening a game asset folder in the full folder-aware UI.
$dirCtx = Join-Path $ClassRoot "Directory\shell\$ContextVerb"
New-Item -Path (Join-Path $dirCtx 'command') -Force | Out-Null
Set-ItemProperty -LiteralPath $dirCtx -Name '(default)' -Value '用 RPGMViewer 打开此文件夹'
Set-ItemProperty -LiteralPath $dirCtx -Name 'MUIVerb' -Value '用 RPGMViewer 打开此文件夹'
Set-ItemProperty -LiteralPath $dirCtx -Name 'Icon' -Value $IconValue
Set-ItemProperty -LiteralPath (Join-Path $dirCtx 'command') -Name '(default)' -Value $Command

# Windows Settings -> Apps -> Default apps can show RPGMViewer and its supported types.
$cap = Join-Path $SettingsRoot 'Capabilities'
$fileAssoc = Join-Path $cap 'FileAssociations'
New-Item -Path $fileAssoc -Force | Out-Null
Set-ItemProperty -LiteralPath $cap -Name 'ApplicationName' -Value 'RPGMViewer'
Set-ItemProperty -LiteralPath $cap -Name 'ApplicationDescription' -Value '查看 RPGMViewer 图片、加密音频和 LQA1 视频；网格浏览与统一媒体播放器'
Set-ItemProperty -LiteralPath $cap -Name 'ApplicationIcon' -Value $IconValue
foreach ($ext in $PlainExtensions) { Set-ItemProperty -LiteralPath $fileAssoc -Name $ext -Value $MediaProgId }
foreach ($ext in $EncryptedExtensions) { Set-ItemProperty -LiteralPath $fileAssoc -Name $ext -Value $EncryptedProgId }
$registered = Join-Path $ClassRoot 'RegisteredApplications'
New-Item -Path $registered -Force | Out-Null
Set-ItemProperty -LiteralPath $registered -Name 'RPGMViewer' -Value 'Software\RPGMViewer\Capabilities'

Invoke-ShellRefresh

Write-Host ''
Write-Host 'RPGMViewer 文件打开集成安装完成' -ForegroundColor Green
Write-Host "  程序：$ExePath"
Write-Host "  命令：$Command"
Write-Host '  已添加：右键“用 RPGMViewer 打开”（图片/音频/视频及加密后缀）'
Write-Host '          右键文件夹“用 RPGMViewer 打开此文件夹”'
Write-Host '          打开方式列表 / Windows 设置中的 RPGMViewer'
Write-Host '  加密专用后缀默认关联： .png_ .rpgmvp .ogg_ .rpgmvo .m4a_ .rpgmvm'
if ($SetPlainDefaults) {
    if ($plainSkippedDefault.Count -gt 0) {
        Write-Host "  以下普通后缀已有用户默认程序，未被覆盖：$($plainSkippedDefault -join ' ')" -ForegroundColor Yellow
    }
    Write-Host '  已对没有默认程序的普通后缀写入 RPGMViewer 默认值。'
}
Write-Host ''
Write-Host '普通 .ogg/.webm/.png 等由 Windows UserChoice 保护，本脚本不篡改你的既有默认播放器。'
Write-Host '在游戏文件夹里右键目标文件 -> “用 RPGMViewer 打开”（Windows 11 在“显示更多选项”里）。'
Write-Host '若想让双击直接默认用它：右键 -> 打开方式 -> 选择其他应用 -> RPGMViewer -> 始终；'
Write-Host '或到 Windows 设置 -> 应用 -> 默认应用 -> RPGMViewer 选择文件类型。'
Write-Host '卸载：运行 卸载.cmd，或本脚本加 -Uninstall。'
