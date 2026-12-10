#Requires -Version 5.1
<#
    RPGM Viewer —— Explorer 文件关联安装 / 卸载脚本

    只写入 HKEY_CURRENT_USER，不需要管理员权限，也不会改动系统级关联。
    默认接管两类扩展名（它们平时没有默认程序，改了不影响其它软件）：
        .png_      新版 RPG Maker (MZ) 加密图片
        .rpgmvp    旧版 RPG Maker (MV) 加密图片

    用法：
        powershell -ExecutionPolicy Bypass -File install-associations.ps1
        powershell -ExecutionPolicy Bypass -File install-associations.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [string]$ExePath,
    [string]$IconPath,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'

$ProgId       = 'RPGMViewer.EncryptedImage'
$FriendlyName = 'RPGM 加密图片素材'
$Extensions   = @('.png_', '.rpgmvp')
$ClassRoot    = 'HKCU:\Software\Classes'

function Invoke-ShellRefresh {
    try {
        Add-Type -Namespace RpgmViewer -Name Shell32 -MemberDefinition @'
[DllImport("shell32.dll", CharSet = CharSet.Auto, SetLastError = true)]
public static extern void SHChangeNotify(int eventId, int flags, IntPtr item1, IntPtr item2);
'@ -ErrorAction Stop
        [RpgmViewer.Shell32]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
    }
    catch {
        try { & ie4uinit.exe -show } catch { }
    }
}

function Remove-OurValues {
    foreach ($ext in $Extensions) {
        $keyPath = Join-Path $ClassRoot $ext
        if (-not (Test-Path -LiteralPath $keyPath)) { continue }

        $current = (Get-ItemProperty -LiteralPath $keyPath -Name '(default)' -ErrorAction SilentlyContinue).'(default)'
        if ($current -eq $ProgId) {
            Remove-ItemProperty -LiteralPath $keyPath -Name '(default)' -ErrorAction SilentlyContinue
        }

        $withKey = Join-Path $keyPath 'OpenWithProgids'
        if (Test-Path -LiteralPath $withKey) {
            Remove-ItemProperty -LiteralPath $withKey -Name $ProgId -ErrorAction SilentlyContinue
            $left = @(Get-ItemProperty -LiteralPath $withKey -ErrorAction SilentlyContinue)
            if ($left.Count -le 1 -and @(Get-ChildItem -LiteralPath $withKey -ErrorAction SilentlyContinue).Count -eq 0) {
                Remove-Item -LiteralPath $withKey -Force -ErrorAction SilentlyContinue
            }
        }

        $children = @(Get-ChildItem -LiteralPath $keyPath -ErrorAction SilentlyContinue)
        $values   = @(Get-ItemProperty -LiteralPath $keyPath -ErrorAction SilentlyContinue)
        if ($children.Count -eq 0 -and $values.Count -le 1) {
            Remove-Item -LiteralPath $keyPath -Force -ErrorAction SilentlyContinue
        }
    }

    $progKey = Join-Path $ClassRoot $ProgId
    if (Test-Path -LiteralPath $progKey) {
        Remove-Item -LiteralPath $progKey -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($Uninstall) {
    Remove-OurValues
    Invoke-ShellRefresh
    Write-Host '已卸载：.png_ / .rpgmvp 与 RPGM Viewer 的关联已移除。' -ForegroundColor Green
    return
}

# --- 安装 ---------------------------------------------------------------

if (-not $ExePath) {
    $candidate = Join-Path $PSScriptRoot 'RPGMViewer.exe'
    if (Test-Path -LiteralPath $candidate) { $ExePath = $candidate }
}

if (-not $ExePath -or -not (Test-Path -LiteralPath $ExePath)) {
    throw "找不到程序文件，请把本脚本和 RPGMViewer.exe 放在同一个目录，或用 -ExePath 指定路径。"
}
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path

if (-not $IconPath) {
    $iconCandidate = Join-Path $PSScriptRoot 'viewer.ico'
    if (Test-Path -LiteralPath $iconCandidate) { $IconPath = $iconCandidate }
}
if ($IconPath -and (Test-Path -LiteralPath $IconPath)) {
    $IconValue = '"' + (Resolve-Path -LiteralPath $IconPath).Path + '"'
}
else {
    $IconValue = '"' + $ExePath + '",0'
}

$command = '"' + $ExePath + '" "%1"'

# 1) ProgID：类型的显示名、图标、打开命令
$progKey = Join-Path $ClassRoot $ProgId
New-Item -Path (Join-Path $progKey 'shell\open\command') -Force | Out-Null
New-Item -Path (Join-Path $progKey 'DefaultIcon') -Force | Out-Null

Set-ItemProperty -LiteralPath $progKey -Name '(default)' -Value $FriendlyName
Set-ItemProperty -LiteralPath (Join-Path $progKey 'DefaultIcon') -Name '(default)' -Value $IconValue
Set-ItemProperty -LiteralPath (Join-Path $progKey 'shell\open\command') -Name '(default)' -Value $command

# 2) 扩展名 -> ProgID
foreach ($ext in $Extensions) {
    $keyPath = Join-Path $ClassRoot $ext
    New-Item -Path $keyPath -Force | Out-Null
    Set-ItemProperty -LiteralPath $keyPath -Name '(default)' -Value $ProgId

    if ($ext -like '.png_') {
        Set-ItemProperty -LiteralPath $keyPath -Name 'Content Type' -Value 'image/png' -ErrorAction SilentlyContinue
    }

    $withKey = Join-Path $keyPath 'OpenWithProgids'
    New-Item -Path $withKey -Force | Out-Null
    New-ItemProperty -LiteralPath $withKey -Name $ProgId -PropertyType String -Value '' -Force | Out-Null
}

Invoke-ShellRefresh

Write-Host ''
Write-Host '安装完成 ✔' -ForegroundColor Green
Write-Host "  程序： $ExePath"
Write-Host "  已关联： $($Extensions -join ', ')"
Write-Host ''
Write-Host '现在双击 .png_ / .rpgmvp 文件就会直接用 RPGM Viewer 打开。'
Write-Host '如果资源管理器仍弹出“选择打开方式”：右键 → 打开方式 → 选择其他应用 → 选 RPGMViewer.exe 并勾选“始终使用”。'
Write-Host '卸载：运行 uninstall.cmd（或本脚本加 -Uninstall）。'
