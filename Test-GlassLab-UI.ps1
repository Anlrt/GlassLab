# Windows PowerShell 5.1 and PowerShell 7. Run next to the Glass Lab executables.
[CmdletBinding()]
param([switch]$Quick, [switch]$Full)
if ($Quick -and $Full) { throw 'Choose either -Quick or -Full.' }
$ErrorActionPreference = 'Stop'
$name = 'GlassLab-UI-{0}-{1}' -f (Get-Date -Format yyyyMMdd-HHmmss), [guid]::NewGuid().ToString('N').Substring(0,8)
$folder = Join-Path $PSScriptRoot $name
$files = [Collections.Generic.List[string]]::new()
$files.Add('status.txt')
$failed = $false

function Write-CheckStatus([string]$Message) {
    Write-Host $Message
    [IO.File]::AppendAllText((Join-Path $folder 'status.txt'), $Message + [Environment]::NewLine)
}

# All arguments below are fixed flags or simple relative names. Keep paths and
# raw process errors out of the report. Wait for GUI executables as well.
function Invoke-GlassTool($Backend, $Tool, $Options) {
    Write-Host "  $Backend $Tool $Options"
    $p = [Diagnostics.Process]::new()
    try {
        $s = $p.StartInfo
        $s.FileName = Join-Path $PSScriptRoot "$Tool.exe"
        $s.WorkingDirectory = $folder
        $s.Arguments = $Options
        $s.UseShellExecute = $false
        $s.CreateNoWindow = $Options -notlike '--display-test *'
        $s.RedirectStandardOutput = $true
        $s.RedirectStandardError = $true
        $s.StandardOutputEncoding = [Text.Encoding]::UTF8
        if ($Backend -ne 'host') { $s.EnvironmentVariables['WGPU_BACKEND'] = $Backend }
        [void]$p.Start()
        $stdout = $p.StandardOutput.ReadToEndAsync()
        $stderr = $p.StandardError.ReadToEndAsync()
        $timeout = if ($Options -match '^--(bench|stress) ') { 900000 } else { 180000 }
        if (!$p.WaitForExit($timeout)) {
            $p.Kill()
            Write-CheckStatus "$Backend $Tool timeout"
            throw 'Timeout'
        }
        if ($p.ExitCode -ne 0) {
            if ($Tool -eq 'GlassControlStress' -and !$Options -and !$stdout.Result -and
                $stderr.Result -match 'No suitable graphics adapter|NotFound\s*\{') {
                return $null
            }
            Write-CheckStatus "$Backend $Tool exit=$($p.ExitCode)"
            throw 'Run failed'
        }
        return $stdout.Result
    } finally { $p.Dispose() }
}

function Read-SwitchRun($Backend, $Options) {
    $text = Invoke-GlassTool $Backend 'GlassControlStress' $Options
    if ($null -eq $text) { return }
    $rows = @($text -split '\r?\n' | ConvertFrom-Csv)
    $sizes = if ($Backend -eq 'host') { '10,10,50,50,100,100,500,500' } else { '10,50,100,500' }
    if (($rows.controls -join ',') -ne $sizes -or $text -match '[A-Za-z]:[\\/]|\\\\') { throw 'Invalid CSV' }
    if ($Backend -eq 'host' -and ($rows.implementation -join ',') -ne
        ('explicit,declarative,' * 4).TrimEnd(',')) { throw 'Missing CPU pair' }
    foreach ($row in $rows) {
        if ($Backend -ne 'host' -and ($row.wall_ms -notmatch '^\d+(\.\d+)?$' -or
            ($Options -eq '--declarative' -and $row.implementation -ne 'declarative'))) {
            throw 'Invalid GPU data'
        }
        if ($row.backend -ne $Backend -or $row.workload -ne 'switches-v1' -or
            $row.host_us -notmatch '^\d+(\.\d+)?$' -or $row.passes -ne '2') { throw 'Invalid data' }
    }
    if ($rows[0].adapter -match 'Basic Render Driver|llvmpipe|SwiftShader') { return }
    return $text
}

function Save-CheckCsv($File, $Data) {
    [IO.File]::WriteAllText((Join-Path $folder $File), $Data)
    $files.Add($File)
}

function Add-Preview($Relative) {
    if ([IO.FileInfo]::new((Join-Path $folder $Relative)).Length -lt 100) { throw 'Missing image' }
    $files.Add($Relative)
}

try {
    [void](New-Item -ItemType Directory -Path $folder)
    $version = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $PSScriptRoot 'GlassLab.exe')).ProductVersion
    if ($version -notmatch '^[0-9.]+$') { $version = 'unknown' }
    Write-CheckStatus "Glass Lab $version quick=$Quick full=$Full"
    if ($Full) { Write-Host 'Keep the display active during each 48-second fullscreen session. Esc ends that session.' }
    $backends = @()
    try {
        $pairs = if ($Quick) { 1 } else { 3 }
        for ($i = 1; $i -le $pairs; $i++) {
            $cpu = Read-SwitchRun 'host' '--host-only'
            if (!$cpu) { throw 'Missing CPU data' }
            Save-CheckCsv "run$i-host-controls.csv" $cpu
        }
        Write-CheckStatus "host paired OK count=$pairs"
    } catch { $failed = $true; Write-CheckStatus 'host paired FAILED' }

    $preview = 'dx12'
    if (!$Quick) {
        $preview = $null
        foreach ($api in 'dx12','vulkan') {
            try {
                $direct = Read-SwitchRun $api ''
                if (!$direct) {
                    Write-CheckStatus "$api SKIPPED unavailable or software adapter"
                    continue
                }
                $first = $direct | ConvertFrom-Csv | Select-Object -First 1
                # The adapter probe doubles as the first explicit sample.
                for ($i = 1; $i -le $pairs; $i++) {
                    if ($i -gt 1 -and $i % 2 -eq 1) { $direct = Read-SwitchRun $api '' }
                    $bound = Read-SwitchRun $api '--declarative'
                    if ($i % 2 -eq 0) { $direct = Read-SwitchRun $api '' }
                    if (!$direct -or !$bound) { throw 'Missing GPU data' }
                    foreach ($data in $direct,$bound) {
                        $sample = $data | ConvertFrom-Csv | Select-Object -First 1
                        if ($sample.adapter -ne $first.adapter -or $sample.driver -ne $first.driver) {
                            throw 'Mismatched adapters'
                        }
                    }
                    Save-CheckCsv "run$i-explicit-$api-controls.csv" $direct
                    Save-CheckCsv "run$i-declarative-$api-controls.csv" $bound
                }
                Write-CheckStatus "$api paired OK count=$pairs"
                $backends += $api
                if (!$preview) { $preview = $api }
            } catch { $failed = $true; Write-CheckStatus "$api paired FAILED"; continue }
            try {
                $null = Invoke-GlassTool $api 'GlassLab' '--smoke-recovery'
                Write-CheckStatus "$api recovery OK"
            } catch { $failed = $true; Write-CheckStatus "$api recovery FAILED" }
            try {
                $dest = "$api-home"
                $null = Invoke-GlassTool $api 'GlassHome' "--report $dest"
                $rows = @(Import-Csv -LiteralPath (Join-Path $folder "$dest/home.csv"))
                $grid = @($rows | Where-Object { $_.scene -eq 'library' })
                if ($rows.Count -ne 6 -or ($grid.items -join ',') -ne '10,100,1000' -or
                    @($rows | Where-Object { $_.backend -ne $api -or [int]$_.drawn_max -le 0 }).Count) {
                    throw 'Invalid home report'
                }
                $files.Add("$dest/home.csv")
                foreach ($image in 'home','library','dialog','audio','audio-drag','navigation-drag') { Add-Preview "$dest/$image.png" }
                Write-CheckStatus "$api home OK"
            } catch { $failed = $true; Write-CheckStatus "$api home FAILED" }
        }
        if (!$preview) { $failed = $true; Write-CheckStatus 'No usable hardware backend' }
    }
    if ($preview) {
        foreach ($model in 'projected','enhanced','classic') {
            try {
                $dest = "$preview-$model"
                $options = "--preview $dest"
                if ($model -ne 'projected') { $options += " --$model" }
                $null = Invoke-GlassTool $preview 'GlassLab' $options
                $png = @(Get-ChildItem -LiteralPath (Join-Path $folder $dest) -File -Filter '*.png')
                if ($png.Count -lt 14) { throw 'Incomplete preview' }
                foreach ($image in $png) { Add-Preview "$dest/$($image.Name)" }
                Write-CheckStatus "$dest preview OK count=$($png.Count)"
            } catch { $failed = $true; Write-CheckStatus "$preview $model preview FAILED" }
            try {
                $review = "$preview-$model/review"
                $options = "--ui-review $review"
                if ($model -ne 'projected') { $options += " --$model" }
                $null = Invoke-GlassTool $preview 'GlassLab' $options
                if (@(Import-Csv -LiteralPath (Join-Path $folder "$review/layout.csv")).Count -ne 12) {
                    throw 'Missing layout data'
                }
                $files.Add("$review/layout.csv")
                foreach ($image in 'menu-motion','fusion','mixer-0','mixer-1','mixer-2') {
                    Add-Preview "$review/$image.png"
                }
                Write-CheckStatus "$preview $model review OK"
            } catch { $failed = $true; Write-CheckStatus "$preview $model review FAILED" }
        }
        try {
            $null = Invoke-GlassTool $preview 'GlassControls' '--preview GlassControls.png'
            Add-Preview 'GlassControls.png'
            Write-CheckStatus "$preview GlassControls OK"
        } catch { $failed = $true; Write-CheckStatus "$preview GlassControls FAILED" }
    }
    if ($Full) {
        foreach ($api in $backends) {
            foreach ($test in 'bench','stress','display-test') {
                try {
                    $dest = if ($test -eq 'display-test') { "$api-frames.csv" } else { "$api-$test" }
                    $null = Invoke-GlassTool $api 'GlassLab' "--$test $dest"
                    if ($test -eq 'display-test') {
                        $lines = [IO.File]::ReadAllLines((Join-Path $folder $dest))
                        $files.Add($dest)
                        $rows = @($lines | Select-Object -Skip 1 | ConvertFrom-Csv)
                        $usable = @($rows | Where-Object {
                            $_.auto -eq 'true' -and $_.focused -eq 'true' -and $_.occluded -eq 'false' -and
                            $_.interrupted -eq 'false' -and [int]$_.presents -gt 0 -and [int]$_.refresh_millihertz -gt 0
                        })
                        Write-CheckStatus "$api display active intervals=$($usable.Count)/$($rows.Count)"
                        if ($rows.Count -lt 48 -or !$usable.Count) { throw 'Incomplete display session' }
                    } else {
                        $reports = if ($test -eq 'bench') { 'bench.csv' } else {
                            'stress.csv','memory.csv','passes.csv','gpu.csv','optics.csv','entry.csv','composition.csv'
                        }
                        foreach ($file in @('results.txt') + $reports) {
                            $path = Join-Path $folder "$dest/$file"
                            if (![IO.File]::Exists($path)) { throw 'Missing report' }
                            $files.Add("$dest/$file")
                        }
                    }
                    Write-CheckStatus "$api $test exit=0"
                } catch { $failed = $true; Write-CheckStatus "$api $test exit=1" }
            }
        }
    }
    $result = if ($failed) { 'INCOMPLETE' } else { 'OK' }
    Write-CheckStatus "Result $result"
    Add-Type -AssemblyName System.IO.Compression,System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::Open("$folder.zip", [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $files) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, (Join-Path $folder $file), $file, [IO.Compression.CompressionLevel]::Fastest)
        }
    } finally { $archive.Dispose() }
    Write-Host "Saved $name.zip beside the executables."
    if ($failed) { exit 1 }
    exit 0
} catch {
    Write-Host 'Setup or archive failed. Check the extracted build, write access and disk space.'
    exit 2
}
