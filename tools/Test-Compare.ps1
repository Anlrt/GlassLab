#requires -Version 5.1
# Synthetic reports. No driver, GPU, compiled binaries or network required.
$ErrorActionPreference = 'Stop'
$tool = Join-Path $PSScriptRoot 'Compare-GlassLab.ps1'
$root = Join-Path ([IO.Path]::GetTempPath()) ('glass-lab-' + [guid]::NewGuid().ToString('N'))
$before = Join-Path $root baseline
$after = Join-Path $root candidate
$noise = Join-Path $root outlier
$frames = 'backend,width,height,scene,layered,mean_ms,slowest_batch_ms,variant,optics'
$menu = 'DX12,1920,1080,3,true,1.00,1.1,menu,Enhanced'
$flat = 'DX12,1920,1080,3,false,0.10,0.2,menu,Enhanced'
$gpu = 'backend,width,height,scene,samples,median_gpu_ms,p95_gpu_ms,max_gpu_ms,optics'

function Write-Fixture($Directory, $Lines, $Name = 'bench.csv') {
    Set-Content -LiteralPath (Join-Path $Directory $Name) -Value $Lines -Encoding ASCII
}

function Assert-Comparison($Label, $Expected, $Pattern, $Options = @{}) {
    if (!$Options.ContainsKey('Baseline')) { $Options.Baseline = $before }
    if (!$Options.ContainsKey('Candidate')) { $Options.Candidate = $after }
    $result = & $tool @Options 2>&1 3>&1
    $code = $LASTEXITCODE
    if ($code -ne $Expected -or ($result -join ' ') -notmatch $Pattern) {
        throw "$Label expected exit $Expected and '$Pattern', got $code. $result"
    }
    Write-Output "Pass - $Label"
}

try {
    $dirs = New-Item -ItemType Directory -Path $before, $after, $noise
    Write-Fixture $before @($frames, $menu, $flat)
    Write-Fixture $after @($frames, $flat.Replace('0.10,','0.11,'), $menu.Replace('1.00,','1.04,'))
    Assert-Comparison 'Reordered rows below one of the two limits' 0 '2 matched, 0 unmatched, 0 regressions'
    Assert-Comparison 'Lower absolute threshold' 1 'SLOW.*\+10.00%.*flat' @{ToleranceMs='0.005'}
    Write-Fixture $after @($frames, $menu.Replace('1.00,','1.20,'), $flat)
    Assert-Comparison 'Known slowdown' 1 'SLOW.*\+0.20000.*\+20.00%'
    Assert-Comparison 'Tolerance boundary' 0 '0 regressions' @{TolerancePercent='20'}
    Write-Fixture $after @($frames, $menu, $flat)
    Write-Fixture $noise @($frames, $menu.Replace('1.00,','8.00,'), $flat)
    $repeat = Join-Path $root repeat
    $dirs += New-Item -ItemType Directory -Path $repeat
    Write-Fixture $repeat @($frames, $menu, $flat)
    Assert-Comparison 'One outlier across three runs' 0 '1/3' @{Candidate=@($after, $noise, $repeat)}

    Write-Fixture $after @($frames, $menu.Replace('Enhanced','Classic'))
    Assert-Comparison 'No common optical model' 2 'No matching configurations'
    Write-Fixture $after @($frames, $menu)
    Assert-Comparison 'Incomplete frame data' 0 '1 matched, 1 unmatched'
    Assert-Comparison 'Strict coverage' 2 'Incompatible reports' @{Strict=$true}
    Write-Fixture $after @($frames, $menu, $menu)
    Assert-Comparison 'Duplicate configuration' 2 'Duplicate Frame'
    Write-Fixture $after @($frames, $menu.Replace('1.00,','NaN,'))
    Assert-Comparison 'Malformed timing' 2 'Invalid timing'
    Write-Fixture $after @($frames, $menu, $flat)
    Write-Fixture $before @($gpu, 'DX12,1920,1080,menu,32,1,1,1,Enhanced') 'gpu.csv'
    Write-Fixture $after @($gpu, 'DX12,1920,1080,menu,0,,,,Enhanced') 'gpu.csv'
    Assert-Comparison 'GPU timestamps unavailable' 0 '2 matched, 1 unmatched, 0 regressions'
    Write-Fixture $after @($gpu, 'DX12,1920,1080,menu,32,1.25,1.3,1.5,Enhanced') 'gpu.csv'
    Assert-Comparison 'GPU regression separate from frame times' 1 'SLOW.*\+25.00%.*GPU'
    $composition = 'backend,width,height,case,optics,source,moving_glass,sim_hz,warmup_frames,batches,frames_per_batch,limited,mean_ms,median_batch_ms_per_frame,p95_batch_ms_per_frame'
    $live = 'DX12,1920,1080,live,Enhanced,dynamic,true,60,4,20,4,false,1.3,1.00,1.6'
    Write-Fixture $before @($composition, $live) 'composition.csv'
    Write-Fixture $after @($composition, $live.Replace('1.00','1.20')) 'composition.csv'
    Assert-Comparison 'Composition uses batch medians only' 1 'SLOW.*\+20.00%.*Composition' @{Composition=$true}
    Write-Fixture $after @($composition, $live.Replace('20,4,false','10,4,true')) 'composition.csv'
    Assert-Comparison 'Composition requires the same batch count' 2 'No matching configurations' @{Composition=$true}
    Write-Fixture $after @($composition, $live.Replace('20,4,false','0,4,true')) 'composition.csv'
    Assert-Comparison 'Composition rejects invalid counts' 2 'Invalid batches' @{Composition=$true}
    Assert-Comparison 'Default comparison preserves legacy metrics' 1 '3 matched, 0 unmatched, 1 regressions'
    $partial = Join-Path $after 'vulkan-bench'
    $dirs += New-Item -ItemType Directory -Path $partial
    Write-Fixture $partial @($frames, 'VULKAN,1920,1080,3,true,')
    Write-Fixture $after 'vulkan bench exit=1' 'status.txt'
    Assert-Comparison 'Unsupported backend reported' 1 'Backend or test unavailable'
    Write-Fixture $before @('DX12   DiscreteGpu   Device A', 'Driver 1') 'results.txt'
    Write-Fixture $after @('DX12   DiscreteGpu   Device B', 'Driver 2') 'results.txt'
    Assert-Comparison 'Hardware warning' 1 'adapter mismatch'
    Assert-Comparison 'Driver mismatch takes precedence in strict mode' 2 'driver mismatch' @{Strict=$true}

    $controls = 'backend,width,height,controls,passes,frames,host_us,wall_ms'
    $legacy = @($controls) + @(10,50,100,500 | ForEach-Object { "DX12,1920,1080,$_,2,80,10,0.2" })
    $modern = @("$controls,adapter,driver,workload") + @($legacy[1..4] | ForEach-Object { "$_,Device A,1,switches-v1" })
    $meta = Join-Path $before 'dx12-bench'
    $dirs += New-Item -ItemType Directory -Path $meta
    Write-Fixture $meta @('DX12   DiscreteGpu   Device A', 'Driver 1') 'results.txt'
    Write-Fixture $before $legacy 'dx12-controls.csv'
    Write-Fixture $after $modern 'dx12-controls.csv'
    Write-Fixture $after 'dx12 controls exit=0' 'status.txt'
    $opts = @{Controls=$true;Strict=$true}
    Assert-Comparison 'Use legacy sibling metadata' 0 '4 configurations matched' $opts
    Write-Fixture $after ($modern -replace ',10,0.2,',',35,0.2,') 'dx12-controls.csv'
    Assert-Comparison 'Host microseconds use converted limit' 1 'host_us=10/35 SLOW' $opts
    Write-Fixture $after ($modern -replace ',2,80,',',3,80,') 'dx12-controls.csv'
    Assert-Comparison 'Optical pass increase' 1 'passes=2/3 MORE' $opts
    Write-Fixture $after ($modern -replace 'Device A','Device B') 'dx12-controls.csv'
    Assert-Comparison 'Never mix controls adapters' 2 'missing from' $opts
    Write-Fixture $after $modern[0..3] 'dx12-controls.csv'
    Assert-Comparison 'Incomplete controls capture' 2 'missing controls=500' $opts
    Write-Fixture $after 'dx12 controls exit=1' 'status.txt'
    Assert-Comparison 'Failed controls capture' 2 'failed or unsupported' $opts

    $declarative = @("$($modern[0]),implementation") + @($modern[1..4] | ForEach-Object { "$_,declarative" })
    Write-Fixture $after $declarative 'dx12-controls.csv'
    Write-Fixture $after 'dx12 controls exit=0' 'status.txt'
    Assert-Comparison 'Keep implementations separate by default' 2 'missing from' $opts
    $opts.ExplicitVsDeclarative = $true
    Assert-Comparison 'Legacy GPU versus declarative' 0 'explicit/declarative.*wall_ms=0.2/0.2' $opts
    Write-Fixture $after ($declarative -replace 'Device A','Device B') 'dx12-controls.csv'
    Assert-Comparison 'Cross-implementation adapter mismatch' 2 'missing from' $opts

    $hostRows = @($declarative[0]) + @(10,50,100,500 | ForEach-Object {
        "HOST,1920,1080,$_,2,24,10,,,,switches-v1,explicit"
        "HOST,1920,1080,$_,2,24,35,,,,switches-v1,declarative"
    })
    Write-Fixture $before $hostRows 'host-controls.csv'
    $paired = Join-Path $before 'host-controls.csv'
    $opts = @{Controls=$true;Strict=$true;Baseline=$paired;Candidate=$paired}
    Assert-Comparison 'Host paths stay independent across builds' 0 '8 configurations matched' $opts
    $opts.ExplicitVsDeclarative = $true
    Assert-Comparison 'Paired host comparison' 1 'HOST.*samples=1/1 host_us=10/35 SLOW passes=2/2 4 configurations matched' $opts
    Write-Fixture $before $hostRows[0..7] 'host-controls.csv'
    Assert-Comparison 'Incomplete declarative coverage' 2 'missing controls=500' $opts
    Write-Fixture $before ($hostRows -replace '35,,,,','35,0.2,,,') 'host-controls.csv'
    Assert-Comparison 'Host-only has no GPU wall time' 2 'Unexpected GPU data' $opts
    Write-Fixture $before ($hostRows -replace 'declarative','invalid') 'host-controls.csv'
    Assert-Comparison 'Invalid implementation' 2 'Invalid implementation' $opts
    Assert-Comparison 'Flag requires Controls' 2 'requires -Controls' @{ExplicitVsDeclarative=$true}

    $head = '# Glass Lab 0.4.0 | DX12 | Device A | 60000 mHz'
    $columns = 'scene,auto,ui_visible,layered,focused,occluded,width,height,presents,max_gap_ms,max_encode_ms,p95_gap_ms,p99_gap_ms,interrupted,refresh_millihertz,mixer_open,optics'
    $sample = '6,true,true,true,true,false,1920,1080,60,18,3,16,17,false,60000,false,Enhanced'
    $steps = $sample,$sample,('5'+$sample.Substring(1)),$sample,($sample -replace 'false,60000','true,60000')
    Write-Fixture $before (@($head,$columns) + $steps) 'dx12-frames.csv'
    $display = @($head,"$columns,first_gap_ms,first_encode_ms") + @($steps | ForEach-Object { "$_,16,2" })
    Write-Fixture $after $display 'dx12-frames.csv'
    $opts = @{Display=$true;Strict=$true}
    Assert-Comparison 'Display phase, excluded row and legacy metrics' 0 'excluded 1 interrupted.*re-entry.*first_gap_ms=n/a/16.*steady' $opts
    Write-Fixture $after ($display -replace ',60000,',',120000,') 'dx12-frames.csv'
    Assert-Comparison 'Do not mix observed refresh rates' 2 'missing from' $opts
    Write-Fixture $before (@($head,$columns) + $steps[0..2]) 'dx12-frames.csv'
    Write-Fixture $after $display 'dx12-frames.csv'
    Assert-Comparison 'Show candidate-only re-entry on legacy comparison' 0 're-entry.*max_gap_ms=n/a/18' @{Display=$true}
} finally {
    # Delete only the generated fixture files. Never recursively delete a temp path.
    [array]::Reverse($dirs)
    foreach ($dir in $dirs) {
        foreach ($name in 'bench.csv', 'gpu.csv', 'composition.csv', 'status.txt', 'results.txt', 'dx12-controls.csv', 'host-controls.csv', 'dx12-frames.csv') {
            $file = Join-Path $dir.FullName $name
            if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
        }
        [IO.Directory]::Delete($dir.FullName)
    }
    if (Test-Path -LiteralPath $root) { [IO.Directory]::Delete($root) }
}
exit 0
