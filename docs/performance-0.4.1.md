# Glass Lab 0.4.1 performance checks

The 0.4.0 trace on a Ryzen 7 5800H with integrated Radeon graphics showed a peak gap between returns from Present of 86.77 ms on DX12 and 24.74 ms on Vulkan during the first second of Layers at 4K 60 Hz. The trace recorded one-second maxima. It cannot attribute the entire gap to pipeline creation. The results below come from a different machine. The [Radeon retest](https://github.com/Anlrt/GlassLab/issues/14) remains open.

## First use

The demo prepares the live backdrop pipeline during graphics initialization and submits a 4×4 draw. It keeps the pipeline until the device changes and releases the full-size texture on leaving Layers or trimming targets. This moves potentially expensive work to launch and device recovery. It also incurs startup work for users who never visit Layers.

The table reports median elapsed milliseconds from seven runs of `entry.csv` in 0.4.1. Each case renders one 3840 × 2160 backdrop and waits for the GPU. It excludes the glass, window and presentation.

| Backend | New pipeline, total | Of which setup | First frame after warmup | Texture retained | Texture recreated |
|---|---:|---:|---:|---:|---:|
| DX12 | 46.750 | 43.373 | 1.670 | 0.448 | 1.410 |
| Vulkan | 2.497 | 1.147 | 1.288 | 0.372 | 1.057 |

The 4K case runs first. Driver caches remain enabled. The prewarmed case uses a second pipeline created in the same process, so it can also benefit from driver caching. Its column excludes preparation. The diagnostic warmup in `results.txt` waits for completion, whereas the app queues the warmup without a separate wait. Display latency requires a separate measurement.

## Copy work and frame time

Windows x64, GeForce RTX 5070 Ti, NVIDIA 610.88, Enhanced optics. Seven pairs of [0.4.0](https://github.com/Anlrt/GlassLab/commit/2c14710) and the 0.4.1 candidate ran in alternating order. Run `Test-GlassLab.cmd --offscreen` in each build and use [Compare-GlassLab.ps1](../tools/README.md) with `-Strict`, then with `-Strict -Composition`. The first three pairs preceded the display-log extension. The offscreen workloads stayed the same.

At 4K, time in milliseconds is the median across runs. `copy` comes from a second, instrumented run. GPU frame time comes from `gpu.csv` and offscreen wall time from `bench.csv`. The latter includes CPU work and synchronization. All three exclude display timing.

| Scene | Copy, 0.4.0 → 0.4.1 | GPU frame, 0.4.0 → 0.4.1 | Wall time, 0.4.0 → 0.4.1 |
|---|---:|---:|---:|
| DX12 Quick Settings | 0.13277 → 0.10845 | 0.44518 → 0.42096 | 0.70983 → 0.69003 |
| DX12 mixer | 0.16981 → 0.13498 | 0.52578 → 0.48973 | 0.84964 → 0.83242 |
| Vulkan Quick Settings | 0.13984 → 0.12846 | 0.38102 → 0.36862 | 0.62725 → 0.61395 |
| Vulkan mixer | 0.18290 → 0.17694 | 0.45010 → 0.44243 | 0.71085 → 0.73203 |

The DX12 mixer copy phase improved in all seven pairs. Its run medians ranged from 0.1673 to 0.1714 ms in 0.4.0 and 0.1314 to 0.1429 ms in 0.4.1. Whole-frame results were noisier. For example, Vulkan mixer GPU time fell 1.7% while wall time rose 3.0%. None of the 72 wall-time or 32 GPU comparisons exceeded both slowdown thresholds of 5% and 0.02 ms after seven pairs.

With in-pass timestamps the profiler keeps the aggregate `copy` series and splits it into `backdrop-draw` and `tile-copy`. The latter includes completion of the preceding render pass. Medians and percentiles do not add. Without in-pass timestamps, use `composite`. When GPU timestamps are unavailable the three GPU reports contain only headers.

## Composition timing

The separate 20-batch comparison flagged two of twelve configurations. The live backdrop at 1080p on DX12 rose from 0.24326 to 0.26700 ms per frame (+9.8%). At 4K on Vulkan it rose from 0.57521 to 0.61646 ms (+7.2%). These are medians of batch averages, including a wait every four frames.

For a follow-up, two separate diagnostic builds ran only the composition benchmark, without the stress, profiling or entry tests ahead of it. We changed `BATCHES` to 160 and the time limit to 10 seconds on both versions. All seven additional pairs completed 640 measured frames per case. The same two workloads measured 0.24690 → 0.23881 ms (−3.3%) and 0.55843 → 0.55900 ms (+0.1%). None of the twelve longer comparisons crossed both thresholds. The original slowdowns were not reproduced under these conditions. Keep the two series separate because the warmup history and duration differ.

An earlier diagnostic run was discarded because the candidate had reused a build artifact that printed per-tile counters during the timed loop. The repeated comparison used separate package identities and verified empty diagnostic logs. The counters were confined to the capture experiment and are absent from the distributed executable.

## Image and memory checks

The compact path applies above 2,621,440 pixels. It keeps the full sampling grid and one scratch allocation. Distant regions can share a render pass while using separate backdrop scissors and transfers. Overlaps merge. The planner considers 2–32 surfaces, allows at most eight regions and requires savings of at least 131,072 pixels and 30% of the bounding rectangle. These thresholds are heuristics. Ink retains the original full-canvas coordinates.

- All 1,436 standard pairs matched pixel for pixel on the same backend across versions. Each backend contributed 690 sequence frames and 14 previews per optical model.
- In separate capture builds the preview viewport was set to 3840 × 2160. We also saved animation ticks 0, 2, 5, 9, 14, 21, 33 and 56 of Quick Settings and the mixer. All 120 additional pairs matched. These include 116 pairs at 4K and four optical comparison sheets at 1408 × 820. In each instrumented run, 35 intermediate transfers covered 80,296,571 pixels versus 96,977,312 for their full bounding rectangles (−17.2%). This measures pixel area. Physical bandwidth was not measured.
- [Stack tests](../tests/stack_gpu.rs) compare reused layers against full repaints at odd dimensions, including clipped shadows, changing frost, overlapping and separated surfaces, and ink outside the tile.
- On each backend, all fourteen `memory.csv` reports matched byte for byte. At 4K with six passes in cycle three, wgpu reported 99.06 MiB allocated / 172 MiB reserved on DX12 and 96.18 / 140 MiB on Vulkan. At the end of the cycle after target release these figures fell to 5.25 / 44 and 4.66 / 44 MiB. These counters describe the stress workload and exclude the display surface.
- Hidden recovery runs passed on both backends. A separate hidden test exercised both scene entries and all 48 log rows with accelerated sampling. It verifies the log structure only.

## Integrated GPU follow-up

Run `Test-GlassLab.cmd` without `--offscreen` on the same display, driver, quality and power settings as the original test. Keep the window active. Check data rows 29 and 41 in each display log for the first entry and re-entry. Compare `max_gap_ms` and `max_encode_ms` against the 0.4.0 maxima. Use the new `first_gap_ms` and `first_encode_ms` to distinguish the first frame from later peaks. Compare steady intervals separately and skip interrupted samples. A 60 Hz trace cannot establish 120 Hz presentation.
