# Projected glass edge quality in 0.6.9

This comparison uses the same Optical Study drawing and the Projected model in each build. It covers three changes since 0.6.6.

- **0.6.7** separates the dark edge, soft inner reflection and spectral glint. Saturated reflections fade under direct light and stay visible on curved shoulders.
- **0.6.8** steers the transmitted image towards the short axis of a capsule. A broad return profile narrows the rail on the curved end. Circles and fused groups keep their original sampling axes.
- **0.6.9** integrates the cubic return profile where a clear rim compresses many background pixels into one. Eight samples share the colour channels with a first-order correction for small spectral offsets. The shader blends back to the existing filter for shallow gradients and frosted surfaces. The vertex stage now prepares the capsule axis and material coefficients.

The spectral correction is an approximation. The filter only addresses aliasing from the compressed return along the local normal. It cannot remove all temporal aliasing from moving, high-frequency artwork.

## Edge checks

Run `cargo test --locked --test optical_edges --test rim_sampling -- --ignored --nocapture` with `WGPU_BACKEND` set to `dx12` or `vulkan`. The tests cover the two ends of a rail in both orientations, a neutral edge, a coloured reflection and an isolated black-to-white transition.

At a return depth of 172 and width of 6, the maximum slope is 43 source pixels per screen pixel. The synthetic edge moves through five offsets in one pixel. Values below are sRGB bytes from the DX12 capture. A half-covered pixel has value 188 in this encoding.

| Offset (px) | −0.375 | −0.125 | 0 | +0.125 | +0.375 |
|---|---:|---:|---:|---:|---:|
| Before filtering (0.6.8) | 0 | 0 | 188 | 255 | 255 |
| Filtered (0.6.9) | 99 | 165 | 188 | 207 | 241 |

### Panel at two scales

Compare `GlassStudy.exe --clean --preview native.png` with `GlassStudy.exe --clean --2x --preview large.png`. For each build, decode RGB to linear light and average each 2×2 block of the large frame. Inside the left and right corner rectangles, retain pixels with max channel minus min channel above 0.11 in either image. Report mean absolute error across the three channels in [0, 1]. Rectangles use half-open pixel coordinates in the 1902 × 732 capture.

| Region | 0.6.6 | 0.6.8 | 0.6.9 |
|---|---:|---:|---:|
| Left, x 1070–1255 and y 384–450 | 0.02903 | 0.03989 | 0.01153 |
| Right, x 1450–1650 and y 384–450 | 0.02972 | 0.03383 | 0.01066 |

Each version is compared to its own double-resolution render. The illuminated area and the set of coloured pixels vary with the model. This measures consistency across scales. It does not measure fidelity to a reference photograph or perceived smoothness on a TV.

## GPU cost

Windows, NVIDIA GeForce RTX 5070 Ti, release builds, offscreen GPU timestamps in milliseconds. Each cell is the median of three runs of the indicated statistic. Each run uses 48 measured samples per scene and model after warm-up. Alternating the order of the two executables reduces warm-up bias. Percentages use unrounded medians. [Per-run measurements](rim-069.csv).

| Backend | Height | Workload | 0.6.6 median | 0.6.6 p95 | 0.6.9 median | 0.6.9 p95 | Median change |
|---|---:|---|---:|---:|---:|---:|---:|
| DX12 | 1080 | still | 0.1073 | 0.1168 | 0.1128 | 0.1267 | 5.1% |
| DX12 | 1080 | motion | 0.1102 | 0.1204 | 0.1153 | 0.1309 | 4.6% |
| DX12 | 1080 | fusion-40 | 0.1065 | 0.1118 | 0.1124 | 0.1159 | 5.6% |
| DX12 | 2160 | still | 0.4558 | 0.4885 | 0.4824 | 0.5321 | 5.8% |
| DX12 | 2160 | motion | 0.4663 | 0.5084 | 0.4849 | 0.5236 | 4.0% |
| DX12 | 2160 | fusion-40 | 0.3960 | 0.4146 | 0.4165 | 0.4357 | 5.2% |
| VULKAN | 1080 | still | 0.0882 | 0.0906 | 0.0938 | 0.0946 | 6.3% |
| VULKAN | 1080 | motion | 0.0895 | 0.0951 | 0.0950 | 0.1008 | 6.2% |
| VULKAN | 1080 | fusion-40 | 0.0820 | 0.0836 | 0.0874 | 0.0882 | 6.6% |
| VULKAN | 2160 | still | 0.3576 | 0.3604 | 0.3762 | 0.3776 | 5.2% |
| VULKAN | 2160 | motion | 0.3644 | 0.3855 | 0.3820 | 0.4021 | 4.8% |
| VULKAN | 2160 | fusion-40 | 0.3005 | 0.3026 | 0.3190 | 0.3209 | 6.2% |

Follow the [benchmark procedure](projected.md#reproduction) on both versions and compare the Projected rows. The motion case covers the full ten-second timeline. The fusion scene contains 40 moving pairs. The timings exclude CPU simulation, presentation and readback. Review on the Ryzen 7 5800H and at TV viewing distance remains in [#50](https://github.com/Anlrt/GlassLab/issues/50).
