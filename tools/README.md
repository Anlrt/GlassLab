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

Read `$LASTEXITCODE` immediately after the command. An automated check can propagate it with `exit $LASTEXITCODE`.

| Code | Meaning |
| --- | --- |
| 0 | At least one matching row and no slowdown above both limits |
| 1 | At least one matching row exceeded both limits |
| 2 | Invalid input, no comparable data, or a mismatch rejected by `-Strict` |

Use `-Strict` to reject unmatched rows and adapter or driver differences even when other rows match. If both builds lack GPU timestamps, the frame comparison can still run.

Run `.\tools\Test-Compare.ps1` for synthetic fixtures without a GPU or a Glass Lab build.
