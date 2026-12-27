# Glass Lab 0.3.4 performance notes

On an NVIDIA GeForce RTX 5070 Ti, the largest improvement came from reducing intermediate texture size. At 3840 × 2160 with six optical passes, the wgpu allocator used 27.75 MiB less on both backends. Frame time changed less. The median relative change across 72 offscreen frame configurations was −1.6%.

## Reproduce the comparison

Build [0.3.3](https://github.com/Anlrt/GlassLab/commit/73217306ed826a694bcdbb6e2c160ebcc6dec80d) and the 0.3.4 candidate with the release profile. Run `Test-GlassLab.cmd --offscreen` in each build folder. Keep the two sets of result folders separate. Use the [comparison script](../tools/README.md) with `-Strict`.

These measurements used Windows x64, NVIDIA driver 610.88 and Enhanced optics. Each build ran seven times with alternating order across pairs. Each run included both DX12 and Vulkan and the hidden device recovery test. The tests exclude presentation, physical input and display synchronisation. Integrated GPU frame pacing remains unverified.

## GPU time

Each entry gives the median of seven run medians in milliseconds, from 0.3.3 to 0.3.4. Each run measured 32 warmed-up frames. Detailed pass timestamps come from a separate run. Lower values are faster.

| Scene | DX12 at 1080p | Vulkan at 1080p | DX12 at 4K | Vulkan at 4K |
|---|---:|---:|---:|---:|
| Menu | 0.0766 → 0.0738 | 0.0647 → 0.0620 | 0.2663 → 0.2557 | 0.2335 → 0.2183 |
| Quick Settings | 0.1221 → 0.1206 | 0.1060 → 0.1039 | 0.4289 → 0.4427 | 0.3794 → 0.3801 |
| Mixer | 0.1510 → 0.1498 | 0.1334 → 0.1307 | 0.5146 → 0.5187 | 0.4560 → 0.4481 |
| Lens under fixed light | 0.0340 → 0.0330 | 0.0274 → 0.0249 | 0.1009 → 0.0907 | 0.0847 → 0.0758 |

Quick Settings on DX12 at 4K took 3.2% longer on the GPU. Its full offscreen frame cost increased from 0.473 to 0.486 ms. None of the 72 frame and 32 GPU comparisons exceeded both 5% and 0.02 ms.

The separate stress test with 500 moving objects over alternating textures showed a 6.4% increase in Vulkan 4K frame time. Seven additional pairs of Vulkan stress runs measured 0.3330 → 0.3410 ms (+2.4%). The ranges overlapped. This workload warrants a follow-up on integrated graphics.

## Intermediate memory and rendering choices

The table gives allocated / reserved MiB after GPU completion in the third resolution cycle. These counters cover resources tracked by wgpu. The capture target and display buffers are excluded.

| 4K, six passes | 0.3.3 | 0.3.4 |
|---|---:|---:|
| DX12 | 126.81 / 236 | 99.06 / 172 |
| Vulkan | 123.93 / 204 | 96.18 / 140 |

An early build applied the local tile to every size. The extra copy and ink pass increased DX12 mixer frame time at 1080p from 0.199 to 0.229 ms in three runs. The final implementation alternates complete images up to 2,621,440 pixels and uses tiles above that threshold. The threshold is a heuristic between measured sizes. After returning to two layers, allocation remained stable across three resolution cycles.

In `passes.csv`, the largest cost for moving focus on a stationary menu was the backdrop copy. Glass shading dominated when moving the menu or opening the mixer. Regenerating a procedural wallpaper cost more than either. A useful next experiment is to measure retained output on hosts that can preserve destination pixels across frames.

## Image checks

On each backend, all 690 Enhanced animation frames and 22 preview images across Classic and Enhanced matched their 0.3.3 PNG checksums. GPU tests compare a reused stack against independent full repaints at odd dimensions, including partially offscreen glass, changing blur and text outside the local tile.
