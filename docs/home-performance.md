# Glass Home measurements

[Collection guide](collections.md) · [Home capture](home.png) · [0.6.2 DX12 CSV](home-062-dx12.csv) · [0.6.2 Vulkan CSV](home-062-vulkan.csv)

## How to reproduce

Build with `./build.ps1`. Run the following in PowerShell from the repository root. Choose a new output folder for each run. The report command replaces its own files in an existing folder.

```powershell
foreach ($api in 'dx12','vulkan') {
    $env:WGPU_BACKEND = $api
    Start-Process .\dist\GlassHome.exe -ArgumentList "--report $api-home" -Wait
}
```

The packaged UI script also runs the reports and stores them alongside its other checks. For an offscreen build without winit use `cargo run --release --no-default-features --features drawing --example home -- --report home-check`. To snap motion, put `--reduced-motion` before `--report`.

## 0.6.2 with adaptive glass

The [material settings](materials.md) used for these captures were the default half-size backdrop and full-precision colour. On a GeForce RTX 5070 Ti at 1440 × 810, the 1,000-item grid still drew at most 24 cards and retained 36 cells in the active collection. Home and the grid used at most two passes. The dialog and audio views used at most four. The runner captures the held selector and slider after the timed batches. The CSV files report one offscreen run per backend. They do not measure display pacing or integrated GPU performance.

In a separate run with `--quarter-backdrop --half-color`, Vulkan enabled f16 colour and DX12 retained f32 on this machine. In the precision test with matching backdrop settings, the largest channel difference from f32 was 1 out of 255 on Vulkan and 0 on DX12.

## 0.6.0 reference run

[Original capture](https://github.com/Anlrt/GlassLab/blob/09cf008933bd73d96499f068b61ecbb5d037d754/docs/home.png) · [0.6.0 DX12 CSV](home-dx12.csv) · [0.6.0 Vulkan CSV](home-vulkan.csv)

Windows x64, Ryzen 9 9900X, GeForce RTX 5070 Ti, DX12 driver 32.0.16.1088 and Vulkan driver NVIDIA 610.88. Each backend rendered four 1440 × 810 views with motion enabled. The grid used six columns. The captured files are `home.png`, `library.png`, `dialog.png` and `audio.png`. Across those four views, the largest absolute RGB channel difference between DX12 and Vulkan was 3 on a 0–255 scale. All 39 pre-existing DX12 reference PNGs matched the local 0.5.9 run byte for byte.

| Scene | Entries | Max drawn | Max retained | Planned passes | DX12 host µs | Vulkan host µs | DX12 wall ms | Vulkan wall ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Home | 16 | 6 | 9 | 2 | 24.00 | 22.18 | 0.909 | 0.586 |
| Library | 10 | 10 | 10 | 2 | 12.12 | 14.90 | 0.769 | 0.472 |
| Library | 100 | 24 | 36 | 2 | 25.12 | 21.97 | 0.808 | 0.733 |
| Library | 1,000 | 24 | 36 | 2 | 23.24 | 16.38 | 1.032 | 0.601 |
| Favorites dialog | 1,000 | 18 | 24 | 4 | 18.15 | 17.62 | 0.294 | 0.419 |
| Audio overlay | 16 | 6 | 7 | 4 | 31.01 | 23.59 | 0.456 | 0.404 |

The 100 and 1,000 item lists retained the same number of active cells. Building the full key index is separate. Its mean time grew from 2.90 to 28.30 µs in the DX12 run and from 3.05 to 30.00 µs in the Vulkan run. The index lives on the CPU. The CSV also records the time spent updating state and locating cells before painting.

The [runner](../examples/home/report.rs) averages eight fresh index builds and excludes them from frame times. Each scene warms up for 16 frames and measures 16 batches of four frames. One input action starts each batch. Animation advances in steps of 1/60 s. Max retained refers to transient cells on the active shelf. A second shelf can retain its own small working set. Model data and the ID index remain proportional to catalogue size.

Host time includes input, motion, layout queries and preparing the drawing. Wall time includes command encoding, submission and one wait per batch. These are averages from one run. They exclude PNG export, window presentation and real controller polling. The short run measures scaling and does not establish a backend ranking or display frame rate. The 5800H measurements from 0.5.9 cover a different workload.

## Host integration follow-up

The example keeps separate keyboard and controller adapters, overlay focus rules, coordinate transforms and the event loop in the host. A 0.7 integration should test the following with a real application-owned surface.

- Expose a reusable way to suspend underlying input during a modal transition and restore a surviving key without duplicating host routing rules.
- Define an invalidation and upload path for externally supplied cover textures with stable identities and explicit device-loss handling.
- Validate a host-owned backdrop, framebuffer and physical-to-logical transforms through resize, focus loss and device recreation. Canvas clipping currently applies to ink. A glass lens crossing a viewport edge needs a separate optical clipping design.
- Keep process launching, playback, audio device management and persistence in the application.
