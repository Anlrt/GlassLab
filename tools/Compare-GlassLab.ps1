#requires -Version 5.1
# Compare offline Glass Lab captures. Exit codes and examples are in tools/README.md.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string[]]$Baseline,
    [Parameter(Mandatory)][string[]]$Candidate,
    [string]$TolerancePercent = '5',
    [string]$ToleranceMs = '0.02',
    [switch]$Strict,
    [switch]$Composition,
    [switch]$Controls,
    [switch]$Display,
    [switch]$ExplicitVsDeclarative
)
$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture

function Get-ReportMedian($Samples) {
    $values = @($Samples | Sort-Object)
    $middle = $values.Count -shr 1
    if ($values.Count % 2) { return $values[$middle] }
    return ($values[$middle - 1] + $values[$middle]) / 2
}

function Read-GlassReport($Path, $Side, $Identities) {
    $samples = @{}
    $reports = if ($Composition) { 'composition.csv' } else { 'bench.csv', 'gpu.csv' }
    $files = foreach ($root in (Get-Item -LiteralPath $Path)) {
        if ($root.PSIsContainer) {
            Get-ChildItem -LiteralPath $root.FullName -Recurse -File |
                Where-Object { $_.Name -in $reports -or $_.Name -eq 'status.txt' }
        } else {
            $root
        }
    }
    # A failed run can leave a partly written CSV in its backend directory.
    $files = $files | Sort-Object FullName -Unique
    $failed = @{}
    foreach ($status in ($files | Where-Object Name -eq 'status.txt')) {
        foreach ($line in (Get-Content -LiteralPath $status.FullName)) {
            if ($line -match '^(\w+) (bench|stress) exit=(-?\d+)$' -and [int]$Matches[3] -ne 0) {
                Write-Warning "$Side $line. Backend or test unavailable."
                $failed[(Join-Path $status.DirectoryName "$($Matches[1])-$($Matches[2])")] = $true
            }
        }
    }
    foreach ($file in $files) {
        if ($file.Name -eq 'status.txt' -or $failed[$file.DirectoryName]) { continue }
        if ($file.Name -notin $reports) { throw "Expected $($reports -join ' or ') at $Path" }
        $gpu = $file.Name -eq 'gpu.csv'
        $metadata = Join-Path $file.DirectoryName 'results.txt'
        $device = $driver = ''
        if (Test-Path -LiteralPath $metadata -PathType Leaf) {
            foreach ($line in (Get-Content -LiteralPath $metadata -Encoding UTF8 -TotalCount 4)) {
                if ($line -match '^\S+\s{2,}\S+\s{2,}(.+)$') { $device = $Matches[1].Trim() }
                if ($line -match '^Driver (.+)$') { $driver = $Matches[1].Trim() }
            }
        }

        $seen = @{}
        foreach ($row in (Import-Csv -LiteralPath $file.FullName -Encoding UTF8)) {
            if ($Composition) {
                $kind = 'Composition'
                $variant = $row.case
                $value = $row.median_batch_ms_per_frame
                foreach ($field in 'sim_hz','warmup_frames','batches','frames_per_batch') {
                    if ($row.$field -notmatch '^[1-9]\d*$') { throw "Invalid $field in $file" }
                }
                if ($row.source -notin 'versioned','dynamic' -or $row.moving_glass -notin 'true','false' -or
                    $row.limited -notin 'true','false') { throw "Invalid composition mode in $file" }
                $layer = "$($row.source) moving=$($row.moving_glass) $($row.sim_hz)Hz warmup=$($row.warmup_frames) $($row.batches)x$($row.frames_per_batch) limited=$($row.limited)"
            } elseif ($gpu) {
                $kind = 'GPU'
                $variant = $row.scene
                $layer = 'full'
                $value = $row.median_gpu_ms
                if ($row.samples -notmatch '^\d+$') { throw "Invalid sample count in $file" }
            } else {
                $kind = 'Frame'
                $variant = $row.variant
                if ($row.layered -notin 'true','false') { throw "Invalid layered mode in $file" }
                $layer = if ($row.layered -eq 'true') { 'full' } else { 'flat' }
                $value = $row.mean_ms
            }
            if ($row.width -notmatch '^[1-9]\d*$' -or $row.height -notmatch '^[1-9]\d*$' -or
                $row.backend -notmatch '^\S+$' -or $variant -notmatch '^\S+$' -or $row.optics -notmatch '^\S+$') {
                throw "Missing or invalid configuration in $file"
            }
            $key = "$kind $($row.backend) $($row.width)x$($row.height) $variant $($row.optics) $layer"
            if ($seen[$key]) { throw "Duplicate $key in $file" }
            $seen[$key] = $true
            if ($seen.Count -eq 1) {
                if ($device) { $Identities["$($row.backend) adapter"] += @($device) }
                if ($driver) { $Identities["$($row.backend) driver"] += @($driver) }
            }
            if ($gpu -and $row.samples -match '^0+$') {
                Write-Warning "$Side $key has no GPU timestamps."
                continue
            }
            $ms = [decimal]0
            if (![decimal]::TryParse($value, [Globalization.NumberStyles]::Float, $invariant, [ref]$ms) -or $ms -le 0) {
                throw "Invalid timing for $key in $file"
            }
            if (!$samples.ContainsKey($key)) { $samples[$key] = [Collections.Generic.List[decimal]]::new() }
            $samples[$key].Add($ms)
        }
        if (!$seen.Count -and !$gpu) { throw "Empty $($file.Name) in $($file.DirectoryName)" }
    }
    if (!$samples.Count) { throw "No usable timings for $Side in $Path" }
    return $samples
}

try {
    $percent = [decimal]::Parse($TolerancePercent, [Globalization.NumberStyles]::Float, $invariant)
    $absolute = [decimal]::Parse($ToleranceMs, [Globalization.NumberStyles]::Float, $invariant)
    if ($percent -lt 0 -or $absolute -lt 0) { throw 'Tolerances must be non-negative.' }
    if ($ExplicitVsDeclarative -and !$Controls) { throw '-ExplicitVsDeclarative requires -Controls.' }
    if ($Controls -or $Display) {
        if ($Composition -or ($Controls -and $Display)) { throw 'Choose one report type.' }
        . (Join-Path $PSScriptRoot 'Compare-Interactive.ps1')
        $status = @{ Matched = 0; Missing = 0; Slow = 0 }
        Compare-InteractiveReports $status
        if (!$status.Matched -or ($Strict -and $status.Missing)) { exit 2 }
        if ($status.Slow) { exit 1 }
        exit 0
    }
    $identities = @{}
    $before = Read-GlassReport $Baseline 'baseline' $identities
    $after = Read-GlassReport $Candidate 'candidate' $identities
    $mismatch = $false
    foreach ($key in $identities.Keys) {
        $values = @($identities[$key] | Sort-Object -Unique)
        if ($values.Count -gt 1) {
            Write-Warning "$key mismatch. Found $($values -join ' and ')."
            $mismatch = $true
        }
    }

    $regressions = $matched = $missing = 0
    Write-Output 'Result   Base ms   Test ms   Delta ms    Change    Runs   Metric Backend Size Scene Optics Mode'
    foreach ($key in (($before.Keys + $after.Keys) | Sort-Object -Unique)) {
        $a = $before[$key]
        $b = $after[$key]
        if (!$a -or !$b) {
            $side = if (!$a) { 'baseline' } else { 'candidate' }
            Write-Warning "$key missing from $side."
            $missing++
            continue
        }
        $old = Get-ReportMedian $a
        $new = Get-ReportMedian $b
        $delta = $new - $old
        $pct = 100 * $delta / $old
        $matched++
        $result = 'OK'
        if ($delta -gt $absolute -and $pct -gt $percent) {
            $regressions++
            $result = 'SLOW'
        }
        $format = '{0,-5} {1,9:F5} {2,9:F5} {3,10:+0.00000;-0.00000;0.00000} {4,8:+0.00;-0.00;0.00}% {5,7}   {6}'
        Write-Output ([string]::Format($invariant, $format, $result, $old, $new, $delta, $pct, "$($a.Count)/$($b.Count)", $key))
    }
    Write-Output "$matched matched, $missing unmatched, $regressions regressions above both $TolerancePercent% and $ToleranceMs ms."
    if (!$matched) { throw 'No matching configurations.' }
    if ($Strict -and ($missing -or $mismatch)) { throw 'Incompatible reports under strict comparison.' }
    if ($regressions) { exit 1 }
    exit 0
} catch {
    Write-Error "Invalid comparison. $($_.Exception.Message)" -ErrorAction Continue
    exit 2
}
