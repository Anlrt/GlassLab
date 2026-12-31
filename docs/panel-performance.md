# Control Panel performance in 0.6.12

[Control Panel](../README.md#control-panel) · [Capture commands](../GUIDE.md#control-panel)

We compared release builds of 0.6.11 and 0.6.12 on a GeForce RTX 5070 Ti under Windows. The window test counts presentations by the application. The offscreen test measures GPU work per rendered frame. The distinction matters when many submitted frames never reach the display.

## Reversing the animation

The replay uses the same handler as a physical Tab press. It opens and closes once, sends 32 distinct presses at 125 ms intervals over four seconds, then allows two seconds to settle. It sends no system-wide input. The window was 2144 × 1206 on a 165 Hz desktop.

On this DX12 adapter the first advertised present mode was Mailbox. The 0.6.11 window accepted that default and requested another draw whenever the spring was moving. One run submitted 1,320 frames during the four seconds, often in pairs. In two further runs with Windows GPU counters active the driver returned images almost immediately, allowing over 14,000 submissions in four seconds. The variation in the old path is important for reproducing load spikes.

0.6.12 requests FIFO and keeps the default queue depth. No fixed 60 or 120 Hz cap is involved. Once the panel is fully hidden, only the simulation advances until a visible rebound or fresh input. An idle window stops drawing.

| Window measurement | DX12 0.6.11 | DX12 0.6.12 | Vulkan 0.6.11 | Vulkan 0.6.12 |
| --- | ---: | ---: | ---: | ---: |
| Submissions during taps, counter runs | 14,370–14,461 | 662–663 | 660 | 665 |
| Submissions during the next two seconds | 3,277–3,334 | 51–53 | 107–108 | 53–54 |
| Approximate process 3D engine busy fraction during taps | 37–38% | 3–7% | 4–5% | 5–7% |

The Windows figures use the change in the process-specific 3D engine counter divided by the change in its 100 ns time base over roughly three seconds inside the tap sequence. Two baseline runs and three optimized runs were sampled per backend. Clock speeds, desktop activity and presentation behaviour can move these percentages. Vulkan already followed the display cadence. We measured no reduction in its busy fraction during rapid taps. All runs stopped presenting within 0.66 s of the end of the tap phase.

## Offscreen GPU time

Three runs per build and backend, alternating build order. The table shows the median of run medians in milliseconds. Each scenario warms up, measures whole frames and then replays the input with separate phase markers. Each simulation step is 1/120 s. Opening uses 60 frames and the other scenarios use 120. Forced static deliberately redraws a stationary panel.

| Resolution and action | DX12 0.6.11 | DX12 0.6.12 | Vulkan 0.6.11 | Vulkan 0.6.12 |
| --- | ---: | ---: | ---: | ---: |
| 1080p opening | 0.0546 | 0.0549 | 0.0480 | 0.0482 |
| 1080p closing | 0.0155 | 0.0155 | 0.0129 | 0.0130 |
| 1080p Tab at 8 Hz | 0.0727 | 0.0728 | 0.0654 | 0.0655 |
| 1080p volume drag | 0.0619 | 0.0206 | 0.0508 | 0.0170 |
| 1080p forced static | 0.0478 | 0.0478 | 0.0375 | 0.0375 |
| 4K opening | 0.1640 | 0.1709 | 0.1532 | 0.1533 |
| 4K closing | 0.0459 | 0.0430 | 0.0387 | 0.0388 |
| 4K Tab at 8 Hz | 0.2375 | 0.2366 | 0.2101 | 0.2100 |
| 4K volume drag | 0.2967 | 0.0395 | 0.2625 | 0.0391 |
| 4K forced static | 0.1471 | 0.1473 | 0.1189 | 0.1189 |

During a volume drag the background and tile glass are stable. At 1080p the middle layer repaints the union of the old and new ink footprints. At 4K the renderer restores the previous glass tile under the changed ink. The 4K drag went from one blur build per frame to zero. Median run p95 for the drag fell from 0.3433 to 0.0400 ms on DX12 and from 0.2637 to 0.0396 ms on Vulkan. Brightness changes the backdrop and still requires fresh glass.

The cost of rendering one Tab frame stayed essentially flat. The 4K DX12 opening median rose by 0.0069 ms and its p95 rose from 0.2855 to 0.3017 ms in this sample. The improvement during repeated input comes from presentation pacing.

## Memory and image checks

The allocator's active byte counts matched after warmup, timing and tracing in each scenario. While cycling fully closed at 4K, active allocations fell from 125.94 to 113.62 MiB on DX12 and from 123.84 to 112.04 MiB on Vulkan. The renderer reuses one blur pyramid as glass moves between planes. The window also retires its intermediate image after a second closed. The allocator figures exclude that window-only timeout and do not measure total driver memory or rule out long-term leaks.

All 36 deterministic PNGs per backend matched the baseline byte for byte at 1279 × 719, 1920 × 1080 and 3840 × 2160. The GPU tests also compare incremental rendering to a cold repaint when ink moves outside the glass, a layer disappears, the source changes or the cache is explicitly released. The tests cover this desktop GPU. Integrated Radeon hardware still needs a separate run.

## Reproduce

From the directory containing GlassPanel.exe, use a fresh output directory and set `WGPU_BACKEND` to `dx12` or `vulkan` for each run.

```powershell
$env:WGPU_BACKEND = 'dx12'
Start-Process .\GlassPanel.exe -ArgumentList '--tab-replay window.csv' -Wait
Start-Process .\GlassPanel.exe -ArgumentList '--benchmark gpu.csv' -Wait
Start-Process .\GlassPanel.exe -ArgumentList '--samples frames' -Wait
```

The window CSV contains CPU intervals and phase names. The device must support timestamp queries for the GPU CSV. Windows engine counters were sampled externally. To compare images, match file names and SHA-256 hashes across builds on the same backend.
