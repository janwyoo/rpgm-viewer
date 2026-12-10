# Build script for the patched rpgm-viewer (viewer mode).
#
# Imports the MSVC environment (link.exe is not on PATH by default), points
# cargo at the workspace-local rustup/cargo homes, and builds offline from the
# vendored crate directory. cargo is invoked through cmd.exe so that its
# progress output on stderr is not turned into PowerShell terminating errors.

param(
    [switch]$DebugBuild,
    [switch]$Check
)

$Workspace = 'C:\Users\easya\Documents\deepseek-harness\default-workspace'
$env:CARGO_HOME = Join-Path $Workspace '.cargo'
$env:RUSTUP_HOME = Join-Path $Workspace '.rustup'
$env:PATH = (Join-Path $Workspace '.cargo\bin') + ';' + $env:PATH

# The linker needs a writable temp dir; the inherited one is not usable here.
$tempDir = Join-Path $Workspace 'tmp'
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null
$env:TMP = $tempDir
$env:TEMP = $tempDir
$env:TMPDIR = $tempDir

$vcvars = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat'
if (Test-Path $vcvars) {
    $lines = & cmd.exe /c "`"$vcvars`" >nul 2>&1 && set"
    foreach ($line in $lines) {
        if ($line -match '^([A-Za-z_][A-Za-z0-9_()]*)=(.*)$') {
            Set-Item -Path "env:$($matches[1])" -Value $matches[2]
        }
    }
    Write-Host 'MSVC environment loaded'
}

if ($Check) {
    $cargoArgs = 'check --offline -p rpgm-viewer'
}
elseif ($DebugBuild) {
    $cargoArgs = 'build --offline -p rpgm-viewer'
}
else {
    $cargoArgs = 'build --release --offline -p rpgm-viewer'
}

Push-Location (Join-Path $Workspace 'rpgm-viewer-src')
try {
    $command = 'cargo ' + $cargoArgs + ' 2>&1'
    & cmd.exe /c $command
    $code = $LASTEXITCODE
}
finally {
    Pop-Location
}

Write-Host "cargo exit code: $code"
exit $code
