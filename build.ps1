[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    $cargo = (Get-Command cargo.exe -ErrorAction SilentlyContinue).Source
    if (!$cargo) { throw 'Cargo was not found. Open a terminal with the Rust MSVC toolchain on PATH.' }
    $options = @('build','--release','--locked','--target-dir','target')
    if ($Offline) { $options += '--offline' }
    & $cargo @options
    if ($LASTEXITCODE) { throw 'Build failed' }
    $out = New-Item -ItemType Directory -Force -Path dist
    Copy-Item -LiteralPath 'target/release/glass-lab.exe' -Destination 'dist/GlassLab.exe' -Force
    Copy-Item -LiteralPath 'vendor/sdl3/SDL3.dll','vendor/sdl3/SDL3-LICENSE.txt','vendor/liquid-rust/LICENSE-MIT','vendor/liquid-rust/LICENSE-APACHE','THIRD_PARTY.md','GUIDE.md' -Destination $out.FullName -Force
    Get-FileHash -LiteralPath 'dist/GlassLab.exe' -Algorithm SHA256
} finally {
    Pop-Location
}
