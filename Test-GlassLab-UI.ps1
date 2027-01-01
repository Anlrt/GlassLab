# Windows PowerShell 5.1 and PowerShell 7. Run next to the Glass Lab executables.
[CmdletBinding()]
param([switch]$Quick, [switch]$Full, [switch]$Appearance, [switch]$Panel)
if (@($Quick,$Full,$Appearance,$Panel | Where-Object { $_ }).Count -gt 1) { throw 'Choose one of -Quick, -Full, -Appearance or -Panel.' }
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
        $s.CreateNoWindow = $Options -notmatch '^--(display-test|tab-replay) '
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
            if ($Tool -eq 'GlassPanel' -and $Options -like '--benchmark *') {
                if ($stderr.Result -match 'GPU encoder timestamps unavailable') { return 'timestamps-unavailable' }
                if ($stderr.Result -match 'No suitable graphics adapter|NotFound\s*\{') { return 'no-adapter' }
            }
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

function Invoke-PanelCheck($Backend) {
    $report = "$Backend-panel.csv"
    $result = Invoke-GlassTool $Backend 'GlassPanel' "--benchmark $report"
    if ($result -eq 'no-adapter') {
        Write-CheckStatus "$Backend SKIPPED unavailable adapter"
        return $false
    }
    if ($result -eq 'timestamps-unavailable') {
        Write-CheckStatus "$Backend GPU encoder timestamps unavailable. Running the window replay only."
    } else {
        $rows = @(Import-Csv -Encoding UTF8 -LiteralPath (Join-Path $folder $report))
        if ($rows.Count -ne 10) { throw 'Missing panel timings' }
        if ($rows[0].adapter -match 'Basic Render Driver|llvmpipe|SwiftShader') {
            Write-CheckStatus "$Backend SKIPPED software adapter"
            return $false
        }
        $cases = 'opening','closing','tab-8hz','volume-drag','forced-static'
        for ($i = 0; $i -lt $rows.Count; $i++) {
            $row = $rows[$i]
            $size = if ($i -lt 5) { '1920x1080' } else { '3840x2160' }
            $count = if ($row.scene -eq 'opening') { 60 } else { 120 }
            if ($row.backend -ne $Backend -or !$row.adapter -or $row.adapter -ne $rows[0].adapter -or
                "$($row.width)x$($row.height)" -ne $size -or $row.scene -ne $cases[$i % 5] -or
                $row.samples -ne $count -or $row.median_gpu_ms -notmatch '^\d+\.\d+$' -or
                $row.p95_gpu_ms -notmatch '^\d+\.\d+$') { throw 'Invalid panel timings' }
        }
        $files.Add($report)
        Write-CheckStatus "$Backend offscreen OK. Forced static measures repeated draws, not idle."
    }
    $log = "$Backend-tab-replay.csv"
    $null = Invoke-GlassTool $Backend 'GlassPanel' "--tab-replay $log"
    $frames = @(Import-Csv -Encoding UTF8 -LiteralPath (Join-Path $folder $log))
    $taps = 0
    $rest = 0
    foreach ($frame in $frames) {
        if ($frame.backend -ne $Backend -or $frame.phase -notin 'warm','tap','rest' -or
            $frame.width -notmatch '^[1-9]\d*$' -or $frame.height -notmatch '^[1-9]\d*$' -or
            $frame.presses -notmatch '^(\d|[12]\d|3[0-2])$') { throw 'Invalid replay frame' }
        foreach ($field in 'elapsed_ms','acquire_ms','encode_submit_ms','present_ms','interval_ms') {
            if ($frame.$field -notmatch '^\d+\.\d+$') { throw 'Invalid replay timing' }
        }
        if ($frame.phase -eq 'tap') { $taps++ }
        if ($frame.phase -eq 'rest') { $rest++ }
    }
    # A fully settled window may have no frames at all in the rest phase.
    if (!$taps -or $frames[-1].presses -ne '32') { throw 'Incomplete replay' }
    $files.Add($log)
    Write-CheckStatus "$Backend window OK $($frames[0].width)x$($frames[0].height) presses=32 tap_frames=$taps rest_frames=$rest last_frame_ms=$($frames[-1].elapsed_ms)"
    return $true
}

# Run only when requested. A new process per preset separates setup, the
# first completed draw and the warm steady-state samples.
function Invoke-AppearanceCheck($Backend) {
    $probe = Read-SwitchRun $Backend ''
    if (!$probe) {
        Write-CheckStatus "$Backend SKIPPED unavailable or software adapter"
        return $false
    }
    $first = $probe | ConvertFrom-Csv | Select-Object -First 1
    $presets = [ordered]@{
        normal = ''
        quarter = ' --quarter-backdrop'
        half = ' --half-color'
        contrast = ' --increase-contrast'
        opaque = ' --reduce-transparency'
    }
    $output = [Collections.Generic.List[object]]::new()
    foreach ($preset in $presets.Keys) {
        $dest = "$Backend-$preset"
        $flags = $presets[$preset]
        $null = Invoke-GlassTool $Backend 'GlassHome' "--appearance-report $dest$flags"
        $rows = @(Import-Csv -Encoding UTF8 -LiteralPath (Join-Path $folder "$dest/appearance.csv"))
        $identity = @($rows | ForEach-Object { "$($_.width)x$($_.height)-$($_.scene)" })
        if (($identity -join ',') -ne '1920x1080-home,1920x1080-audio,3840x2160-home,3840x2160-audio' -or
            $rows[0].init_ms -notmatch '^\d+(\.\d+)?$') {
            throw "Incomplete timings for $dest"
        }
        $scale = if ($preset -eq 'quarter') { 'Quarter' } else { 'Half' }
        $state = 'active'
        if ($preset -eq 'half' -and $rows[0].half_active -ne 'true') {
            $state = 'fallback-f32'
            Write-CheckStatus "$dest half colour unavailable, fallback to f32"
        }
        foreach ($row in $rows) {
            if ($row.backend -ne $Backend -or $row.adapter -ne $first.adapter -or
                ($version -ne 'unknown' -and $row.version -ne $version) -or $row.optics -ne 'Projected' -or
                $row.scale_requested -ne $scale -or $row.backdrop_scale -ne $scale -or
                $row.half_requested -ne [string]($preset -eq 'half') -or
                $row.increase_contrast -ne [string]($preset -eq 'contrast') -or
                $row.reduce_transparency -ne [string]($preset -eq 'opaque') -or
                $row.frames -ne '64' -or $row.wall_ms -notmatch '^\d+(\.\d+)?$' -or
                $row.first_draw_ms -notmatch '^\d+(\.\d+)?$' -or $row.idle_redraw_ms -notmatch '^\d+(\.\d+)?$') {
                throw "Inconsistent data for $dest"
            }
            $output.Add(($row | Select-Object @{n='preset';e={$preset}},@{n='status';e={$state}},*))
        }
        $files.Add("$dest/appearance.csv")
        if (!$backends.Count) {
            foreach ($image in 'home','audio-drag') { Add-Preview "$dest/$image.png" }
        }
        $null = Invoke-GlassTool $Backend 'GlassLab' "--settings-preview $dest$flags"
        $settings = @(Import-Csv -Encoding UTF8 -LiteralPath (Join-Path $folder "$dest/settings.csv"))
        if ($settings.Count -ne 1) { throw "Missing settings metadata for $dest" }
        foreach ($key in 'backend','adapter','version','backdrop_scale','half_active','increase_contrast','reduce_transparency') {
            if ($settings[0].$key -ne $rows[0].$key) { throw "Settings mismatch for $dest ($key)" }
        }
        $files.Add("$dest/settings.csv")
        if (!$backends.Count) { Add-Preview "$dest/QuickSettings.png" }
        Write-CheckStatus "$dest OK"
    }
    $output | Export-Csv -NoTypeInformation -Encoding UTF8 -LiteralPath (Join-Path $folder "$Backend-appearance.csv")
    $files.Add("$Backend-appearance.csv")
    $report = "$Backend-study.csv"
    $null = Invoke-GlassTool $Backend 'GlassStudy' "--benchmark $report"
    $gpu = @(Import-Csv -Encoding UTF8 -LiteralPath (Join-Path $folder $report))
    if ($gpu.Count -eq 1 -and $gpu[0].scene -eq 'timestamps-unavailable') {
        Write-CheckStatus "$Backend GPU encoder timestamps unavailable"
    } elseif ($gpu.Count -ne 18 -or @($gpu | Where-Object {
        $_.backend -ne $Backend -or $_.adapter -ne $first.adapter -or [int]$_.samples -le 0
    }).Count) {
        throw 'Invalid study measurement'
    }
    $files.Add($report)
    return $true
}

try {
    [void](New-Item -ItemType Directory -Path $folder)
    $binary = if ($Panel) { 'GlassPanel.exe' } else { 'GlassLab.exe' }
    $version = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $PSScriptRoot $binary)).ProductVersion
    if ($version -notmatch '^[0-9.]+$') { $version = 'unknown' }
    Write-CheckStatus "Glass Lab $version quick=$Quick full=$Full appearance=$Appearance panel=$Panel"
    if ($Full) { Write-Host 'Keep the display active during each 48-second fullscreen session. Esc ends that session.' }
    $backends = @()
    if ($Appearance -or $Panel) {
        if ($Panel) {
            Write-CheckStatus 'Keep the panel window visible for each 7-second replay. Do not resize or minimize it.'
        } else {
            Write-CheckStatus 'Offscreen only. Presentation is recorded separately with -Full.'
        }
        foreach ($api in 'dx12','vulkan') {
            try {
                $ok = if ($Panel) { Invoke-PanelCheck $api } else { Invoke-AppearanceCheck $api }
                if ($ok) { $backends += $api }
            } catch {
                $failed = $true
                $mode = if ($Panel) { 'panel' } else { 'appearance' }
                Write-CheckStatus "$api $mode FAILED at line $($_.InvocationInfo.ScriptLineNumber)"
            }
        }
        if (!$backends.Count) { $failed = $true; Write-CheckStatus 'No usable hardware backend' }
    } else {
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
                try {
                    $dest = "$api-host"
                    $null = Invoke-GlassTool $api 'GlassHome' "--host-report $dest"
                    $rows = @(Import-Csv -LiteralPath (Join-Path $folder "$dest/host.csv"))
                    $restored = @($rows | Where-Object { $_.phase -eq 'new_device' })
                    if (($restored.cards -join ',') -ne '100,1000' -or
                        @($rows | Where-Object { $_.backend -ne $api -or [int]$_.painted -le 0 }).Count) {
                        throw 'Invalid host report'
                    }
                    $files.Add("$dest/host.csv")
                    foreach ($image in 'host-home','host-library','host-pending','host-restored') { Add-Preview "$dest/$image.png" }
                    Write-CheckStatus "$api host OK"
                } catch { $failed = $true; Write-CheckStatus "$api host FAILED" }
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
