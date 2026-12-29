# Dot-sourced by Compare-GlassLab.ps1 for -Controls and -Display only.
# Keep counts and units separate from the millisecond-only benchmark table.
function Add-ReportGap($Status, $Message) {
    $Status.Missing++
    Write-Warning $Message
}

function Read-InteractiveNumber($Value, $Field, $File) {
    $number = [decimal]0
    if (![decimal]::TryParse($Value, [Globalization.NumberStyles]::Float, $invariant, [ref]$number) -or $number -lt 0) {
        throw "Invalid $Field in $File"
    }
    return $number
}

function Add-InteractiveRow($Samples, $Key, $Row, $Fields, $File) {
    if (!$Samples.ContainsKey($Key)) { $Samples[$Key] = @{} }
    $metrics = $Samples[$Key]
    foreach ($field in $Fields) {
        # Older display logs omit first-frame metrics entirely. A new log can
        # also have a blank first gap immediately after a broken sequence.
        if ($field -like 'first_*' -and !$Row.$field) { continue }
        $value = Read-InteractiveNumber $Row.$field $field $File
        if (!$metrics.ContainsKey($field)) { $metrics[$field] = [Collections.Generic.List[decimal]]::new() }
        $metrics[$field].Add($value)
    }
}

function Read-ControlRun($File, $Samples, $Status, $Side) {
    $rows = @(Import-Csv -LiteralPath $File.FullName -Encoding UTF8)
    if (!$rows.Count) { Add-ReportGap $Status "$Side empty controls report $File"; return }
    $backend = $rows[0].backend
    $adapter = ([string]$rows[0].adapter).Trim()
    $driver = ([string]$rows[0].driver).Trim()
    $workload = $rows[0].workload
    if ($backend -notin 'DX12','VULKAN','HOST') { throw "Invalid backend in $File" }
    $hostOnly = $backend -eq 'HOST'
    if ($File.Name -match '^(\w+)-controls\.csv$' -and $Matches[1] -ne $backend) {
        throw "Backend mismatch in $File"
    }
    if ($null -eq $workload -and !$hostOnly) {
        # 0.5.0 printed only the backend. Use the same run's device metadata.
        $workload = 'switches-v1'
        foreach ($kind in 'bench','stress') {
            $meta = Join-Path $File.DirectoryName "$backend-$kind/results.txt"
            if (!(Test-Path -LiteralPath $meta -PathType Leaf)) { continue }
            $lines = Get-Content -LiteralPath $meta -Encoding UTF8 -TotalCount 4
            if ($lines[0] -notmatch "^$backend\s{2,}\S+\s{2,}(.+)$") { throw "Invalid adapter in $meta" }
            $adapter = $Matches[1].Trim()
            foreach ($line in $lines) {
                if ($line -match '^Driver (.+)$') { $driver = $Matches[1].Trim() }
            }
            break
        }
        Write-Warning "$Side legacy $File uses $workload and sibling metadata where available."
    }
    if (!$hostOnly -and (!$adapter -or !$driver)) {
        Add-ReportGap $Status "$Side adapter or driver unavailable in $File"
        if (!$adapter) { return }
    }
    if (!$workload -or $workload -notmatch '^\S+$') { throw "Missing workload in $File" }
    $wanted = if ($Side -eq 'baseline') { 'explicit' } else { 'declarative' }
    $metrics = if ($hostOnly) { 'host_us','passes' } else { 'host_us','wall_ms','passes' }
    $seen = @{}
    $counts = @{}
    foreach ($r in $rows) {
        $mode = $r.implementation
        # Original offscreen captures are always explicit.
        if ($null -eq $mode -and !$hostOnly) { $mode = 'explicit' }
        if ($mode -notin 'explicit','declarative') { throw "Invalid implementation in $File" }
        if ($hostOnly -and ($r.wall_ms -or $adapter -or $driver)) { throw "Unexpected GPU data in $File" }
        if ($ExplicitVsDeclarative -and $mode -ne $wanted) { continue }
        foreach ($field in 'width','height','controls','frames','passes') {
            if ($r.$field -notmatch '^[1-9]\d*$') { throw "Invalid $field in $File" }
        }
        foreach ($field in 'backend','adapter','driver','workload') {
            if ($r.$field -ne $rows[0].$field) { throw "Inconsistent $field in $File" }
        }
        $key = "$backend $($r.width)x$($r.height) $workload controls=$($r.controls) frames=$($r.frames)"
        if ($ExplicitVsDeclarative) { $key += ' explicit/declarative' }
        elseif ($mode -eq 'declarative') { $key += ' declarative' }
        if (!$hostOnly) { $key += " | $adapter | $driver" }
        if ($seen[$key]) { throw "Duplicate $key in $File" }
        $seen[$key] = $true
        $counts[$mode] += @($r.controls)
        Add-InteractiveRow $Samples $key $r $metrics $File
    }
    if ($workload -eq 'switches-v1') {
        foreach ($mode in $counts.Keys) {
            foreach ($count in 10,50,100,500) {
                if ($counts[$mode] -notcontains "$count") { Add-ReportGap $Status "$Side missing controls=$count ($mode) in $File" }
            }
        }
    }
}

function Read-DisplayRun($File, $Samples, $Status, $Side) {
    $lines = @(Get-Content -LiteralPath $File.FullName -Encoding UTF8)
    if ($lines.Count -lt 3) { Add-ReportGap $Status "$Side empty display report $File"; return }
    if ($lines[0] -notmatch '^# Glass Lab ([^|]+) \| (\S+) \| (.+) \| (\d+) mHz$') {
        throw "Missing display metadata in $File"
    }
    $backend = $Matches[2]
    $adapter = $Matches[3]
    $rows = @($lines[1..($lines.Count-1)] | ConvertFrom-Csv)
    if (!$rows.Count) { throw "Missing display samples in $File" }
    if (!$rows[0].PSObject.Properties['first_gap_ms'] -or !$rows[0].PSObject.Properties['first_encode_ms']) {
        Write-Warning "$Side legacy display log $File lacks first-frame timings."
    }
    $seen = @{}
    $previous = $lastScene = ''
    $ignored = $paused = $index = 0
    $fields = 'p95_gap_ms','p99_gap_ms','max_gap_ms','max_encode_ms','first_gap_ms','first_encode_ms'
    foreach ($r in $rows) {
        $index++
        foreach ($field in 'auto','focused','occluded','interrupted','ui_visible','layered','mixer_open') {
            if ($r.$field -notin 'true','false') { throw "Invalid $field in $File" }
        }
        foreach ($field in 'width','height','scene') {
            if ($r.$field -notmatch '^[1-9]\d*$') { throw "Invalid $field in $File" }
        }
        if ($r.presents -notmatch '^\d+$' -or $r.refresh_millihertz -notmatch '^\d+$' -or !$r.optics) {
            throw "Incomplete display sample in $File"
        }
        $key = "$backend $($r.width)x$($r.height) $($r.refresh_millihertz)mHz scene=$($r.scene) $($r.optics) ui=$($r.ui_visible) layered=$($r.layered) mixer=$($r.mixer_open)"
        # Advance the sequence before filtering interruptions. A later steady
        # sample must never stand in for a missing first frame.
        $phase = 'steady'
        if ($lastScene -ne $r.scene) {
            $phase = if ($seen[$r.scene]) { 're-entry' } else { 'entry' }
            $seen[$r.scene] = $true
        } elseif ($previous -ne $key) {
            $phase = 'change'
        } elseif ($index -eq 33 -and $r.scene -eq '6' -and $File.Name -like '*-frames.csv' -and
                  $rows.Count -in 40,48 -and $rows[28].scene -eq '6' -and $rows[27].scene -eq '5') {
            # Scripted display test changes palette without changing scene.
            $phase = 'palette'
        }
        $previous = $key
        $lastScene = $r.scene
        if ($r.interrupted -eq 'true' -or $r.occluded -eq 'true' -or $r.focused -ne 'true') { $ignored++; continue }
        if ($r.auto -eq 'false') { $paused++; $previous = ''; continue }
        if ([int]$r.presents -eq 0 -or [int]$r.refresh_millihertz -eq 0) {
            Add-ReportGap $Status "$Side no presents or unknown refresh at interval $index in $File"
            continue
        }
        Add-InteractiveRow $Samples "$key $phase | $adapter" $r $fields $File
    }
    Write-Output "$Side $File excluded $ignored interrupted/occluded/unfocused and $paused paused intervals."
}

function Read-InteractiveReports($Paths, $Side, $Samples, $Status) {
    $suffix = if ($Display) { 'frames' } else { 'controls' }
    $test = if ($Display) { 'display-test' } else { 'controls' }
    $files = foreach ($root in (Get-Item -LiteralPath $Paths)) {
        if ($root.PSIsContainer) {
            Get-ChildItem -LiteralPath $root.FullName -Recurse -File |
                Where-Object { $_.Name -like "*-$suffix.csv" -or $_.Name -eq "$suffix.csv" -or $_.Name -eq 'status.txt' }
        } else {
            $root
            $log = Join-Path $root.DirectoryName 'status.txt'
            if (Test-Path -LiteralPath $log -PathType Leaf) { Get-Item -LiteralPath $log }
        }
    }
    $failed = @{}
    $files = $files | Sort-Object FullName -Unique
    $requested = @($files | ForEach-Object { $_.FullName })
    foreach ($log in ($files | Where-Object Name -eq 'status.txt')) {
        foreach ($line in (Get-Content -LiteralPath $log.FullName)) {
            if ($line -notmatch "^(\w+) ($test|bench) exit=(-?\d+)$") { continue }
            $csv = Join-Path $log.DirectoryName "$($Matches[1])-$suffix.csv"
            if ($csv -notin $requested -and (Test-Path -LiteralPath $csv -PathType Leaf)) { continue }
            if ([int]$Matches[3] -ne 0) {
                Add-ReportGap $Status "$Side failed or unsupported backend ($line) in $log"
                $failed[$csv] = $true
            } elseif ($Matches[2] -eq $test -and !(Test-Path -LiteralPath $csv -PathType Leaf)) {
                Add-ReportGap $Status "$Side missing $csv"
            }
        }
    }
    foreach ($file in $files) {
        if ($file.Name -eq 'status.txt' -or $failed[$file.FullName]) { continue }
        if ($Display) { Read-DisplayRun $file $Samples $Status $Side }
        else { Read-ControlRun $file $Samples $Status $Side }
    }
    if (!$Samples.Count) { throw "No usable $suffix data for $Side." }
}

function Compare-InteractiveReports($Status) {
    $before = @{}
    $after = @{}
    Read-InteractiveReports $Baseline baseline $before $Status
    Read-InteractiveReports $Candidate candidate $after $Status
    foreach ($key in (($before.Keys + $after.Keys) | Sort-Object -Unique)) {
        $a = $before[$key]
        $b = $after[$key]
        if (!$a -or !$b) {
            $side = if (!$a) { 'baseline' } else { 'candidate' }
            Add-ReportGap $Status "$key missing from $side."
            if ($Controls) { continue }
            # Keep candidate-only re-entry samples visible against older builds.
            if (!$a) { $a = @{} }
            if (!$b) { $b = @{} }
        } else {
            $Status.Matched++
        }
        $summary = foreach ($field in (($a.Keys + $b.Keys) | Sort-Object -Unique)) {
            $values = foreach ($metrics in $a,$b) {
                $list = $metrics[$field]
                if (!$list) { 'n/a' }
                elseif ($field -like 'max_*' -or $field -eq 'passes') { ($list | Measure-Object -Maximum).Maximum }
                else { Get-ReportMedian $list }
            }
            $old,$new = $values
            $flag = ''
            if ($Controls) {
                $limit = if ($field -eq 'host_us') { $absolute * 1000 } else { $absolute }
                if ($field -eq 'passes') {
                    if ($new -gt $old) { $flag = ' MORE' }
                } elseif ($new - $old -gt $limit -and ($new - $old) * 100 -gt $percent * $old) {
                    $flag = ' SLOW'
                }
                if ($flag) { $Status.Slow++ }
            }
            [string]::Format($invariant, '{0}={1}/{2}{3}', $field, $old, $new, $flag)
        }
        $metric = if ($Controls) { 'host_us' } else { 'max_gap_ms' }
        "$key | samples=$($a[$metric].Count)/$($b[$metric].Count) $($summary -join ' ')"
    }
    $note = if ($Controls) { "$($Status.Slow) regressions" } else { 'display summary only' }
    "$($Status.Matched) configurations matched (baseline/candidate), $($Status.Missing) missing or incompatible, $note."
}
