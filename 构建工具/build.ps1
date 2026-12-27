param(
    [switch]$DebugBuild,
    [switch]$Check
)

$ErrorActionPreference = 'Stop'
$Workspace = Split-Path -Parent $PSScriptRoot
$Decoder = Join-Path $Workspace 'ffmpeg.exe'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Cargo is required. Install the Rust stable toolchain and add it to PATH.'
}
if (-not (Test-Path -LiteralPath $Decoder)) {
    throw "The compile-time decoder input is missing: $Decoder"
}

# Import the Visual Studio x64 compiler environment when this is not already
# a Developer PowerShell session.
if (-not $env:VSCMD_VER) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $vsPath = & $vswhere -latest -products '*' -property installationPath
        if ($vsPath) {
            $vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
            if (Test-Path -LiteralPath $vcvars) {
                $lines = & cmd.exe /c "`"$vcvars`" >nul 2>&1 && set"
                foreach ($line in $lines) {
                    if ($line -match '^([A-Za-z_][A-Za-z0-9_()]*)=(.*)$') {
                        Set-Item -Path "env:$($matches[1])" -Value $matches[2]
                    }
                }
            }
        }
    }
}

$CargoArgs = @('build', '--release', '-p', 'rpgm-viewer')
if ($Check) {
    $CargoArgs = @('check', '-p', 'rpgm-viewer')
}
elseif ($DebugBuild) {
    $CargoArgs = @('build', '-p', 'rpgm-viewer')
}

Push-Location $Workspace
try {
    & cargo @CargoArgs
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}


