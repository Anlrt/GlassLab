# Control Panel in 0.6.13

[English](../README.md#control-panel) · [Русский](../README.ru.md#control-panel) · [Previous investigation and commands](panel-performance.md)

## Migrating the demo

The Control Panel uses [public panel presets](materials.md#control-panel-presets) and a live rail. Optical Study still owns its independent materials. Each capture below matched the corresponding 0.6.12 PNG byte for byte on the same backend.

- 36 frames per backend on DX12 and Vulkan at 1279 × 719, 1920 × 1080 and 3840 × 2160. The sequences cover reversals, closing and a dragged volume lens.
- Another eight DX12 captures at 1600 × 900 with `--held`. Use `--wall 1` or `--wall 3` and try no flags, `--clear`, `--tint` and both. The light Lagoon and dark Aurora samples include the secondary labels, track and raised handle.
- The Lab's five DX12 review sheets for menu, mixer and fusion also match the previous build. The separate renderer regression for adding or removing the last frosted neighbour uses a fresh render as its reference, because the old cached frame could contain a stale clear rim.

## GPU cost

Release builds on the same Windows PC with a GeForce RTX 5070 Ti. Five paired runs per backend, reversing the build order on even runs. Numbers below are medians of the five per-run GPU medians in milliseconds. Use these paired runs for the baseline. Clocks and GPU workload can change between sessions.

| Resolution and action | DX12 0.6.12 | DX12 0.6.13 | Vulkan 0.6.12 | Vulkan 0.6.13 |
| --- | ---: | ---: | ---: | ---: |
| 1080p opening | 0.0608 | 0.0590 | 0.0528 | 0.0528 |
| 1080p closing | 0.0171 | 0.0170 | 0.0145 | 0.0144 |
| 1080p tab-8hz | 0.0807 | 0.0805 | 0.0721 | 0.0719 |
| 1080p volume-drag | 0.0213 | 0.0215 | 0.0182 | 0.0182 |
| 1080p forced-static | 0.0532 | 0.0531 | 0.0418 | 0.0419 |
| 4K opening | 0.1880 | 0.2154 | 0.1946 | 0.1708 |
| 4K closing | 0.0482 | 0.0523 | 0.0434 | 0.0435 |
| 4K tab-8hz | 0.2694 | 0.2685 | 0.2353 | 0.2355 |
| 4K volume-drag | 0.0436 | 0.0435 | 0.0430 | 0.0430 |
| 4K forced-static | 0.1648 | 0.1651 | 0.1333 | 0.1334 |

At 4K the DX12 opening median rose by 0.0275 ms. Four of five 0.6.13 runs took longer than their 0.6.12 counterparts. The median of per-run p95 times during rapid Tab reversals rose from 0.3297 to 0.4305 ms. On Vulkan, opening fell by 0.0238 ms and the Tab p95 rose from 0.2524 to 0.2585 ms. The two versions issued the same mean number of blur builds in these scenarios. The cause of the timing variation remains open. Check these tails on integrated graphics before choosing a quality policy.

Volume dragging still generated zero blur builds per frame. Active allocator bytes agreed at warm-up, timing and trace checkpoints for every 0.6.13 sample. These counters omit total driver memory and power use.

## Presentation and idle work

The 0.6.13 packaged replay used a 2144 × 1206 window. Over the four-second tap phase it submitted 663 frames on DX12 and 665 on Vulkan. The reference runs from 0.6.12 submitted 662–663 and 660 respectively. The 0.6.13 replay submitted 52 and 54 more frames during the two-second settling phase. The last frame began about 0.65 seconds into that phase on both backends. These are submissions by the app. Physical display timing, CPU wakeups and controller latency need independent measurement.

In the public UI, the first positive step after a build checks every control. After that, a test with 500 settled surfaces queues just one control for a press followed by ten moves before the next step. The queue empties on settling. This is a count of simulated controls. Rebuilding the UI, hit testing, painting and presenting have separate costs.

## Remaining hardware checks

Run [the short Panel check](../Test-GlassLab-UI.md#control-panel) on the 5800H. Repeat the interactive review over bright, dark and moving content from TV distance. In particular check secondary text on bright backgrounds and focus visibility while switching between the media buttons. [Issue #50](https://github.com/Anlrt/GlassLab/issues/50) tracks that work separately.
