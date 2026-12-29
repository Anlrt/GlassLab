# Compare Glass Lab performance reports

Place the baseline captures from `Test-GlassLab.cmd` under `before` and the candidate captures under `after`. Keep the machine, driver and settings fixed. Three or more runs per build help limit noise. Run this from the repository root in Windows PowerShell 5.1 or PowerShell 7.

```powershell
.\tools\Compare-GlassLab.ps1 -Baseline .\before -Candidate .\after
```

Each argument accepts a directory, an individual `bench.csv` or `gpu.csv`, or a PowerShell array of paths. The script searches directories recursively. It reads local reports only.

For two builds from 0.4.0 onwards, run the command again with `-Composition` to read only `composition.csv`. This compares the median batch time per frame, including scene construction, submission and the wait at the end of each batch. Source type, motion, simulation rate, warmup, batch count, batch size and the time-limit flag must match. The default comparison still works with older builds.

- **Frame** compares `bench.csv` mean milliseconds per offscreen frame. **GPU** compares `gpu.csv` median GPU milliseconds. Display pacing is outside this check.
- Each row matches the metric, backend, resolution, scene variant, optical model and control mode. GPU captures use full controls. `Runs` gives the baseline and candidate sample counts. The table shows the median across runs for each build and the candidate's absolute and percentage change.
- **SLOW** means the time increase exceeds both `-TolerancePercent 5` and `-ToleranceMs 0.02`. Adjust either limit to the observed noise on the test machine.
- Missing configurations and zero-sample GPU rows are skipped with warnings. Failed benchmark or stress runs recorded in `status.txt` are excluded. Check the warnings for adapter and driver differences from `results.txt`.

## Controls and display reports

Keep the complete results directories, including `status.txt`. Run `Test-GlassLab.cmd` without `--offscreen` for the display log. Keep the application in focus during the two fullscreen runs. Use the same display mode in both builds. Keep `Compare-Interactive.ps1` next to the main script.

```powershell
.\tools\Compare-GlassLab.ps1 -Baseline .\before -Candidate .\after -Controls -Strict
.\tools\Compare-GlassLab.ps1 -Baseline .\before -Candidate .\after -Display
```

Both reports show baseline/candidate pairs. Failed runs, missing configurations and unsupported backends produce warnings. Choose one report type per invocation.

**Controls.** `-Controls` reads `*-controls.csv` for 10, 50, 100 and 500 switches. It matches backend, adapter, driver, resolution, workload, switch count and frame count. Version 0.5.0 has no device fields, so the script infers the `switches-v1` workload and reads the sibling backend's bench or stress `results.txt`. Keep that file with the CSV. Captures without an identifiable adapter are skipped.

- `host_us` and `wall_ms` are the median run averages for host work in microseconds and total offscreen time in milliseconds. The latter includes batched GPU waits. The script converts the absolute tolerance to microseconds for host comparisons.
- `passes` shows the highest planned optical pass count across runs. An increase produces `MORE` independently of timing. These measurements do not predict display FPS.

**Display.** `-Display` summarizes `*-frames.csv` by observed refresh rate in millihertz, adapter, backend, resolution, scene and visual configuration. Verify the driver separately in `results.txt`. The table separates entry, re-entry and steady intervals, configuration changes and the scripted palette change. It counts and excludes interrupted, occluded, unfocused and paused intervals. These are application-side Present intervals. Compare the recorded rate rather than projecting a faster display mode.

The report takes the maximum of interval peaks (`max_gap_ms`, `max_encode_ms`) and the median of each remaining interval statistic in milliseconds. Each p95/p99 describes one interval. The raw per-frame distribution is unavailable. Blank first-frame values and fields missing in older captures appear as `n/a` when only one side supplies them. A candidate-only re-entry remains visible even if the baseline never revisited that scene. Display summaries have no automatic slowdown threshold. For comparisons between different display sequences, omit `-Strict` and inspect the coverage warnings.

## Explicit and declarative switches

For a quick CPU comparison, save both paths in one CSV. Pass the file twice because `-ExplicitVsDeclarative` selects explicit rows from the baseline and declarative rows from the candidate. Without this flag, `-Controls` compares each implementation separately across builds. Older captures without an `implementation` column count as explicit.

```powershell
cargo run --release --no-default-features --features drawing --example control_stress -- --host-only |
    Set-Content -Encoding UTF8 .\host-controls.csv
.\tools\Compare-GlassLab.ps1 -Controls -ExplicitVsDeclarative -Strict -Baseline .\host-controls.csv -Candidate .\host-controls.csv
```

`--host-only` opens no window and creates no GPU device. Each path warms up for 12 frames and measures 24 frames at a simulated 60 Hz. Both reverse every 12 steps. The first path alternates so each goes first on one measured reversal. `host_us` includes the reversal, simulation and composition, with `Ui::sync` on reversals and initial setup outside the timer. The benchmark checks values, motion, lens rectangles and two planned passes after timing each frame. `HOST` rows leave adapter, driver and `wall_ms` blank. Keep CPU captures on the same machine and repeat short runs before drawing conclusions.

For offscreen rendering, keep the same backend for both runs. The default executable keeps the original CSV format. `--declarative` adds the implementation column. Both warm up for 12 frames, then measure 80 with a GPU wait every four frames.

```powershell
$env:WGPU_BACKEND = 'dx12'
cargo run --release --no-default-features --features drawing --example control_stress |
    Set-Content -Encoding UTF8 .\explicit-dx12-controls.csv
cargo run --release --no-default-features --features drawing --example control_stress -- --declarative |
    Set-Content -Encoding UTF8 .\declarative-dx12-controls.csv
.\tools\Compare-GlassLab.ps1 -Controls -ExplicitVsDeclarative -Strict -Baseline .\explicit-dx12-controls.csv -Candidate .\declarative-dx12-controls.csv
```

## Exit codes

Read `$LASTEXITCODE` immediately after the command. An automated check can propagate it with `exit $LASTEXITCODE`.

| Code | Meaning |
| --- | --- |
| 0 | At least one matching row and no slowdown above both limits |
| 1 | At least one matching timing exceeded both limits or a control workload required more passes |
| 2 | Invalid input, no comparable data, or a mismatch rejected by `-Strict` |

Use `-Strict` to reject unmatched rows and adapter or driver differences even when other rows match. If both builds lack GPU timestamps, the frame comparison can still run.

Run `.\tools\Test-Compare.ps1` for synthetic fixtures without a GPU or a Glass Lab build.
