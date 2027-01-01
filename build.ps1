[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    $cargo = (Get-Command cargo.exe -ErrorAction SilentlyContinue).Source
    if (!$cargo) { throw 'Cargo was not found. Open a terminal with the Rust MSVC toolchain on PATH.' }
    $options = @('build','--release','--locked','--target-dir','target',
        '--bin','glass-lab','--example','controls','--example','control_stress','--example','home','--example','panel')
    if ($Offline) { $options += '--offline' }
    & $cargo @options
    if ($LASTEXITCODE) { throw 'Build failed' }
    # Keep the reference shader out of the application binaries.
    $study = @('build','--release','--locked','--target-dir','target','--features','study-optics','--example','study')
    if ($Offline) { $study += '--offline' }
    & $cargo @study
    if ($LASTEXITCODE) { throw 'Optical Study build failed' }
    $out = New-Item -ItemType Directory -Force -Path 'dist'
    $executable = Join-Path $out.FullName 'GlassLab.exe'
    Copy-Item -LiteralPath 'target/release/glass-lab.exe' -Destination $executable -Force
    Copy-Item -LiteralPath 'target/release/examples/controls.exe' -Destination (Join-Path $out.FullName 'GlassControls.exe') -Force
    Copy-Item -LiteralPath 'target/release/examples/home.exe' -Destination (Join-Path $out.FullName 'GlassHome.exe') -Force
    Copy-Item -LiteralPath 'target/release/examples/study.exe' -Destination (Join-Path $out.FullName 'GlassStudy.exe') -Force
    Copy-Item -LiteralPath 'target/release/examples/panel.exe' -Destination (Join-Path $out.FullName 'GlassPanel.exe') -Force
    Copy-Item -LiteralPath 'target/release/examples/control_stress.exe' -Destination (Join-Path $out.FullName 'GlassControlStress.exe') -Force
    Copy-Item -LiteralPath 'vendor/sdl3/SDL3.dll','vendor/sdl3/SDL3-LICENSE.txt','THIRD_PARTY.md','GUIDE.md' -Destination $out.FullName -Force
    $reportTools = New-Item -ItemType Directory -Force -Path (Join-Path $out.FullName 'tools')
    Copy-Item -LiteralPath 'tools/Compare-GlassLab.ps1','tools/Compare-Interactive.ps1','tools/README.md' -Destination $reportTools.FullName -Force
    Copy-Item -LiteralPath 'Test-GlassLab-UI.ps1','Test-GlassLab-UI.md' -Destination $out.FullName -Force
    foreach ($scriptName in 'Test-GlassLab.cmd','Test-GlassLab-UI.cmd','Test-GlassLab-Full.cmd','Test-GlassLab-Appearance.cmd','Test-GlassLab-Panel.cmd') {
        Get-Content -LiteralPath $scriptName | Set-Content -LiteralPath (Join-Path $out.FullName $scriptName) -Encoding ascii
    }
    foreach ($license in 'LICENSE-MIT','LICENSE-APACHE') {
        Copy-Item -LiteralPath $license -Destination (Join-Path $out.FullName "GlassLab-$license") -Force
    }
    Get-FileHash -LiteralPath $executable -Algorithm SHA256
} finally {
    Pop-Location
}
