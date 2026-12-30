# Glass Lab UI check

Extract the whole Windows build into a writable folder. Double-click `Test-GlassLab-UI.cmd` and wait for the ZIP name. You can also run `.\Test-GlassLab-UI.ps1` from Windows PowerShell 5.1 or PowerShell 7. No Rust, network access or fullscreen session is required.

- The default check captures three paired CPU samples, three pairs of explicit and declarative GPU runs for 10, 50, 100 and 500 switches, and hidden-window device recovery. It tries DX12 first, then Vulkan. The second GPU pair runs in reverse order. The comparison tool uses medians of the three run averages.
- The first usable backend renders the Projected, Enhanced and Classic lab previews plus the standalone Glass Controls panel. To run just the CPU pair and DX12 previews, use `.\Test-GlassLab-UI.cmd -Quick`.
- Each run creates a new `GlassLab-UI-*.zip` and matching folder beside the executables. The ZIP contains status, timing CSVs with GPU and driver fields, and generated PNGs. Raw console errors and desktop screenshots are excluded. Review the ZIP before sharing.

Check `status.txt` for skipped backends and failures. Exit 0 means the requested checks completed on at least one backend. Exit 1 indicates incomplete checks, and 2 means setup or archiving failed. Earlier results stay intact.

To compare both paths within one run, use the same result folder twice.

```powershell
$run = '.\GlassLab-UI-<run-name>'
.\tools\Compare-GlassLab.ps1 -Controls -ExplicitVsDeclarative -Baseline $run -Candidate $run
```

The comparison command returns 1 when a metric crosses both tolerance thresholds. A warning here compares two APIs in the same build. Use matching APIs across two build folders for a version comparison.

## Glass Home

For a separate appearance check, use `GlassHome.exe --increase-contrast --reduce-transparency --report home-solid` or `GlassLab.exe --preview lab-solid --increase-contrast --reduce-transparency`. Use a different directory for each run. The two flags also work separately. The Home CSV records `increase_contrast` and `reduce_transparency`. The lab writes the preferences to `results.txt`.

While dragging the page selector or mixer slider, press **C** and **T** independently. Check that the selected item, capture and preview value remain stable. Release to commit. In Home, click the left stick four times to return to the same appearance. Keep the **R** motion preference unchanged during this check.

The default and full checks run `GlassHome.exe --report <backend>-home` on each available hardware backend. Each subfolder contains `home.png`, `library.png`, `dialog.png`, `audio.png` and `home.csv`. After timing, the runner also saves `navigation-drag.png` and `audio-drag.png` to show the lenses under pointer capture. Compare grid rows with 10, 100 and 1,000 items at the same 1440 × 810 viewport. The first index build scales with item count. The visible range includes overscan. The drawn count excludes offscreen cards. The retained count covers the active collection. The timings are offscreen batch averages and exclude PNG encoding.

For a separate run, try `GlassHome.exe --quarter-backdrop --half-color --report home-options`. Check `backdrop_scale`, `half_requested` and `half_active` in the CSV. Devices without shader f16 support keep full precision.

## Full hardware run

Double-click `Test-GlassLab-Full.cmd` (equivalent to `Test-GlassLab-UI.ps1 -Full`) to include benchmarks, stress tests and one 48-second fullscreen session per usable backend in the same report. Stay on the target display, leave the window focused and keep the refresh rate fixed. Esc ends the current session early and marks the report incomplete. Use the same power mode and display settings for a second run. The older `Test-GlassLab.cmd` remains available for earlier workflows.

Read `host_us` as CPU time per update and scene build, and `wall_ms` as offscreen cost including GPU waits. Neither measures display pacing. For pacing use the active, focused, uninterrupted rows in `*-frames.csv`. The control pairs compare explicit controls and declarative `Ui` under the same switch workload. They do not measure form layout. GPU timestamp support is optional. On unsupported adapters the corresponding stress CSVs contain only headers.

## Visual review

Run `GlassLab.exe --ui-review review` for just the review sheets. Add `--enhanced` or `--classic` and choose another folder to compare models. The packaged scripts include all three models under `<backend>-<model>/review/`.

- `mixer-0.png` to `mixer-2.png` show the same panel closed and open at 0.78, 1.0 and 1.25 scale. Check the focus area, cutoffs and row alignment. The `layout.csv` probe times 512 updates and rail lookups per case. Idle controls must request zero frames.
- `menu-motion.png` reads left to right, then top to bottom. Look for clipped letters and abrupt changes when the opening menu briefly reverses.
- `fusion.png` shows approach and separation in a translated group. Paired positions must produce identical pixels within the same invocation.

For hardware feedback, send the ZIP and list your resolution, refresh rate, HDR setting and power mode. In the interactive lab, try switching between controller, keyboard and mouse on Quick Settings. Try disconnecting and reconnecting the controller while the mixer is open. Note any missing focus, stuck buttons, jumps or flicker.
