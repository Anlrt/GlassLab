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

## Control Panel

Run `Test-GlassLab-Panel.cmd` or `.\Test-GlassLab-UI.ps1 -Panel`. Keep the window visible during each seven-second replay. The test uses simulated actions inside GlassPanel and leaves display settings alone.

- `*-panel.csv` contains GPU timings for five scenarios at 1920 × 1080 and 3840 × 2160. The forced static case deliberately repeats identical frames. Adapters without timestamp support can still run the window replay.
- `*-tab-replay.csv` records frames submitted by the application at the reported window size. The four-second tap phase reverses the animation 32 times. The final two seconds include settling and idle time. Check the last frame time in `status.txt`. A quiet tail has no rows. The log cannot establish physical scanout times, CPU wakeups or energy use.
- For a TV check, also try the ordinary Panel window. Use **W**, **M** and **T** over bright and dark artwork. Check the Wi-Fi status, artist, rail labels and controller focus from your normal viewing distance. Record the display mode separately. For the full-screen Lab presentation test use `Test-GlassLab-Full.cmd`.

## Appearance comparison

Run `Test-GlassLab-Appearance.cmd` or `.\Test-GlassLab-UI.ps1 -Appearance` after extracting the Windows package. This opt-in test runs offline, without opening a fullscreen window or changing the display mode. It is separate from the default, quick and full checks.

Each hardware backend runs five fresh Home processes. The normal preset uses the half-size backdrop. The quarter preset filters at one quarter of the dimensions. The half preset requests half precision for final colour. Contrast and opaque change one appearance option each. Each process runs the same Home and audio input sequence at 1920 × 1080 and 3840 × 2160.

In `<backend>-appearance.csv`, read the following fields in milliseconds.

| Field | Measurement |
|---|---|
| `init_ms` | Time from entry into Home to the first prepared scene, once per process. Includes device and pipeline creation. Driver caches may persist across runs. |
| `first_draw_ms` | First completed draw in each scene, including the wait for GPU completion. |
| `idle_redraw_ms` | Mean of 16 forced redraws of the same settled pose. A genuinely idle window can sleep. |
| `wall_ms` | Mean of 64 active frames after 16 warm-up frames. Both steady-state measurements wait after every four frames. |

Use the adapter, driver, version and requested and active options in each row before comparing timings. Treat `fallback-f32` as unavailable half precision. Opaque mode bypasses filtering even though the configured backdrop scale remains in the report. PNG export is outside the timers. The ZIP includes representative Home, nested mixer and Quick Settings captures from the first working backend. Additional images stay in the local results folder.

The separate `<backend>-study.csv` records 48 paired full-redraw GPU samples per model and workload, or `timestamps-unavailable`. See [measurement details](docs/projected.md). Offscreen times exclude display pacing. Use the independent fullscreen check with `-Full` and inspect `*-frames.csv` for actual presentation at the current display settings.

## Glass Home

The UI and Full runs include `GlassHome.exe --host-report host-check` on each working backend. This independent offscreen check records cold and warm frames, scroll, seeks, delayed delivery across reorder and filtering, one updated image, a discarded frame, device replacement and a resize round trip. It uses deterministic reduced motion. The example exits with an error on unexpected uploads, mismatched restored pixels or lost selection.

In `host.csv`, `working_set` includes overscan, `painted` counts clipped-in cards, and `fallback` counts missing images in the working set. `uploads` counts individual image writes during the step. `resident_bytes` counts cache payload only. Both clocks start before stepping Home. `cpu_to_submit_ms` ends at queue submission and `wall_through_wait_ms` includes the device wait. These are individual offscreen samples without readback or PNG export. They cannot establish display FPS.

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
