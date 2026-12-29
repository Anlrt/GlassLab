# Edge sampling and motion in 0.5.8

## Enhanced glass

Dispersion already moved the red, green and blue samples to different points. They previously shared one filtering width estimated from the green ray. Each channel now estimates how much source image one output pixel spans along the local normal. The reversed image uses a width of approximately `rate - 1` texels, converted to a standard deviation by dividing by the square root of twelve. The filter keeps a small floor near the silhouette. When frost already exceeds the cap the shader skips the additional calculation.

This is a local approximation on a curved surface. It changes edge filtering without adding a render pass or an extra colour sample site. Filter taps and arithmetic can still change GPU cost. The Classic shader is unchanged. The two models share the updated deformation solver.

The [rim test](../tests/enhanced_rim.rs) puts three single-pixel stripes under a 16 px radius lens. With a shared footprint the probe in 0.5.7 produced RGB (214, 214, 214). In 0.5.8 the upper and lower probes both produced (214, 198, 148) on a GeForce RTX 5070 Ti using DX12 and Vulkan. This measures a deliberately constructed case. It does not predict the perceived strength of dispersion in a normal scene. See the [rendered comparison](optics.png).

## Motion

At constant input, the droplet now integrates its exponentially decaying drive over the interval, including the saturated portion of a fast reversal. The solution uses a shared pair of coefficient matrices for flow and strain. A single thread-local entry caches only the last exact normalized interval and damping. All control state remains local to each instance.

The [split-frame test](../src/fluid.rs) compares three 50 ms phases at 60, 120 and 360 Hz and an irregular cadence against one integration step per phase. On the old solver a strain component differed by more than 0.0001. The updated solver passes a 0.000002 tolerance for strain and flow vector distances and pressure scale. Contact and changing velocity still need substeps. Suspensions longer than 400 ms remain capped.

## CPU comparison

Windows x64, Ryzen 9 9900X, release builds with default features. Each row gives the median of seven run averages in microseconds per simulated frame. Runs alternated the order of the v0.5.5 and v0.5.8 executables. Use `GlassControlStress.exe --host-only` for each build and compare the folders with [the controls report](../tools/README.md).

| Switches | Explicit 0.5.5 | Explicit 0.5.8 | Ui 0.5.5 | Ui 0.5.8 |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 2.392 | 2.087 | 2.488 | 2.167 |
| 50 | 11.962 | 10.421 | 12.404 | 10.792 |
| 100 | 23.458 | 20.125 | 24.404 | 21.196 |
| 500 | 117.900 | 101.725 | 121.896 | 105.308 |

Each path planned two passes. The host workload includes motion and composition for identical switches. A heterogeneous screen may reuse fewer coefficients. These timings exclude GPU execution, display pacing and the high-level form declaration. See [the protocol](controls.md#comparing-the-two-apis-in-055).
