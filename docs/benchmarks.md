# Benchmarks

Comparison with Windows Task Manager on December 27, 2026. Historical 0.1.0 results are retained below, including runs where Taskmon did not win.

## 0.5.0 candidate, optional modules

A local optimized build with the `module-preview` feature, SHA-256 core `7e7d31f8590ceaa362fe654b09d135aaee60ba1aebE769d9c7f5a2f6f9eddbc1` (case-insensitive). The preview flag changes only the allowed package origin; no downloads occurred while measuring. 14 logical CPUs, Windows classic console, GPU active in all configurations, 1 s process sampling, 15 FPS at idle. Each row pair ran simultaneously for approximately 30 seconds; two alternating rounds in order core, modules, modules, core. CPU is percentage of one logical core; RAM is mean working set summed over processes (shared pages may be counted twice). Taskmon includes its console host and both independent module processes when active. The Task Manager process is measured, not unrelated desktop compositing/GPU work. Desktop background activity was not controlled. Task Manager has many additional features; these are costs of the measured configurations, not equivalent functionality. The CPU difference between the two Taskmon modes is not evidence that modules reduce CPU because workload varied between runs.

| Round | Mode | Task Manager CPU | Taskmon CPU | Task Manager RAM (MiB) | Taskmon RAM (MiB) |
|---:|---|---:|---:|---:|---:|
| 1 | Core | 20.895% | 17.464% | 216.31 | 32.21 |
| 1 | Disk + Network | 18.923% | 15.648% | 217.91 | 50.04 |
| 2 | Disk + Network | 20.225% | 16.845% | 218.79 | 48.12 |
| 2 | Core | 18.152% | 16.852% | 219.18 | 33.60 |

Mean core: 12.1% lower CPU and 84.9% lower RAM. Mean both modules active: 17.0% lower CPU and 77.5% lower RAM. Reproduction: `tools\measure-modules.ps1 -Seconds 30 -Rounds 2`, using the actual pinned module binaries and the same CPU/RAM/GPU settings. This is a developer benchmark only, not a reporting feature in the monitor.

## Historical 0.1.0 (without GPU)

## Summary
| | CPU, share of one core | Memory |
|---|---|---|
| Windows Task Manager | 8.6 to 9.5% | 230 MB |
| This monitor, including the console that draws it | 5.0 to 5.6% | 24 MB |

About 40% less CPU and almost 10 times less memory, on this PC and under these conditions.

## Conditions
- One PC with 14 logical processors. Task Manager and the monitor were open at the same time.
- The panel ran in the classic Windows console (`conhost.exe`). Its cost is included, because it does most of the work.
- CPU is the processor time used, as a share of **one** logical processor. Memory is the working set.
- Not measured: the work of the GPU, desktop compositing (`dwm.exe`) and Windows Terminal.
- Task Manager does much more than this program. This compares the cost of having each one open, not their features.

## Frame rate test
Three builds and Task Manager running together, in two 40-second rounds:

| | Round 1 | Round 2 |
|---|---|---|
| 30 frames per second, first version | 12.40% | 10.62% |
| 30 frames per second, sending half the data | 12.03% | 11.33% |
| **15 frames per second** | **5.63%** | **5.03%** |
| Windows Task Manager | 8.55% | 9.47% |

At 30 frames per second the panel used **more** CPU than Task Manager. Sending less data made no measurable difference; halving the frames halved the cost. So the panel now runs at 15 frames per second and goes up to 30 for 1.5 seconds after a key, click or wheel step. `--smooth` keeps 30 all the time, at the cost shown above.

The 15-frame figures come from a test build fixed at that rate, which is the pace of the released version at rest.

## Program, console and window
Two 30-second runs of `tools\measure-cost.cmd`, both with builds at 30 frames per second:

| | CPU, run 1 | CPU, run 2 | Working set | Private memory |
|---|---|---|---|---|
| Windows Task Manager | 21.77% | 8.25% | 229 to 231 MB | 179 MB |
| Panel, program only | 3.10% | 1.56% | 8 MB | 3 to 4 MB |
| Panel and console | 23.94% | 10.74% | 24 MB | 6 MB |
| Win32 window (`taskmon-gui.exe`) | 2.53% | 0.83% | 15 MB | 3 MB |

Every program used far less in run 2, even the ones that had not changed: the state of the PC matters a lot. Compare rows within a run, never between runs. Memory barely moved.

## Measure yours
Build the project or put the programs in a folder called `ejecutable`, then double-click `tools\measure-cost.cmd`. It takes about a minute and a half, only reads counters and closes nothing but what it opens. Close Windows Terminal first to include it in the test.
