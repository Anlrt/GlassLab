# Projected glass in 0.6.5

See the [0.6.9 edge quality and GPU comparison](rim-quality.md) for subsequent lighting, refraction and filtering changes.

The default renderer projects the silhouette onto the substrate. The shadow remains visible through the lens. Opposing highlights and a dark side reflection follow the light. The explicit two-band profile controls the return ray. The automatic profile keeps shallow interior magnification and grazing reflection. Both use a separate sampling footprint for each refracted colour channel.

`OpticalModel::Enhanced` and `OpticalModel::Classic` remain available. Applications matching the enum exhaustively need a case for `Projected`. The unmodified lighting experiment (`Study`) is compiled only with the `study-optics` feature. In GlassStudy use **V** to cycle between the production model, Enhanced and the study reference.

## GPU measurements

Local Windows run on an NVIDIA GeForce RTX 5070 Ti. Times in milliseconds, lower is better. Each cell reports the median of three runs of the statistic in [the recorded CSV](projected-065.csv). The last two columns compare projected median GPU time with each baseline. No extrapolation to the 5800H.

| Backend | Height | Workload | Enhanced | Study | Projected | Projected p95 | vs Study | vs Enhanced |
|---|---:|---|---:|---:|---:|---:|---:|---:|
| DX12 | 1080 | still | 0.107 | 0.116 | 0.107 | 0.120 | -7.9% | 0.3% |
| DX12 | 1080 | motion | 0.107 | 0.117 | 0.111 | 0.128 | -5.4% | 3.0% |
| DX12 | 1080 | fusion-40 | 0.156 | 0.135 | 0.106 | 0.111 | -21.2% | -31.6% |
| DX12 | 2160 | still | 0.472 | 0.514 | 0.452 | 0.621 | -12.2% | -4.3% |
| DX12 | 2160 | motion | 0.450 | 0.500 | 0.468 | 0.541 | -6.3% | 3.9% |
| DX12 | 2160 | fusion-40 | 0.505 | 0.513 | 0.396 | 0.609 | -22.9% | -21.7% |
| VULKAN | 1080 | still | 0.081 | 0.091 | 0.088 | 0.089 | -3.7% | 8.9% |
| VULKAN | 1080 | motion | 0.081 | 0.092 | 0.089 | 0.095 | -2.5% | 10.4% |
| VULKAN | 1080 | fusion-40 | 0.091 | 0.099 | 0.082 | 0.084 | -16.9% | -10.0% |
| VULKAN | 2160 | still | 0.333 | 0.380 | 0.358 | 0.414 | -5.9% | 7.5% |
| VULKAN | 2160 | motion | 0.333 | 0.381 | 0.364 | 0.572 | -4.3% | 9.4% |
| VULKAN | 2160 | fusion-40 | 0.316 | 0.363 | 0.300 | 0.525 | -17.2% | -5.1% |

The median improved over the study in all sampled cases. Animated glass still costs more than Enhanced on this GPU. The Vulkan 4K fusion workload also shows a higher p95 than the study despite a lower median. Short timings vary with system load and clocks. Fusion uses the standard clear material with automatic width, which the original experiment did not fully implement. The benchmark compares complete models, including those visual differences.

## Reproduction

```powershell
$env:WGPU_BACKEND = 'dx12'
cargo run --locked --release --example study --features study-optics -- --benchmark dx12.csv
$env:WGPU_BACKEND = 'vulkan'
cargo run --locked --release --example study --features study-optics -- --benchmark vulkan.csv
```

The example rotates model order and invalidates retained stages at each switch. Each run includes 12 warm-up frames per model per workload and 48 measured frames. The motion case samples the entire ten-second timeline. Static means the complete scene is redrawn at a fixed pose. Fusion moves 40 independent pairs. Timestamps enclose offscreen encoding on the GPU. They exclude initialization, CPU simulation, readback and presentation.

Clear-only passes specialize the shader to omit the diffuse lookup path. Bounds account for the vertical direction of the shadow and the extra reach of the return ray. A rigid two-part union needs at most one quarter of its smoothing distance in extra padding. Deformed groups keep the wider allowance.
