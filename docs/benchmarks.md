# Benchmarks

Up to version 0.9.0, dotop was called Taskmon, and these measurements use that name.

## Desktop comparison before 0.7.0

On December 27, 2026, we measured versions 0.1.0 through 0.6.0 and a local development build before 0.7.0. Both local rows use the same executable from a working tree based on `d8d302f` (SHA256 `004023df219fdd00abad889e0ed6b39d0697f3ad5bb8f7167a019ad534fb0347`). The 0.7.0 release executable was not measured in this series.

### How we measured

- **Setup.** One Windows PC, build 26300, 14 logical processors. Taskmon showed the 88 × 30 cell overview with one process sample per second, smooth mode off and no optional modules. GPU monitoring was enabled from 0.2.0 onward. Version 0.1.0 lacked this feature.
- **Paired runs.** Taskmon and Task Manager ran together in visible, separate windows. After positioning the terminal, the script waited four seconds. It checked the layout and visibility at the start and every five seconds. Interrupted pairs were discarded. We ran two 30-second passes in reverse order for each of eight configurations in two terminals, for 32 valid pairs.
- **Processes.** For the classic console we added `conhost.exe` to Taskmon. For a fresh Windows Terminal session we added `WindowsTerminal.exe` and `OpenConsole.exe`. The reference was `Taskmgr.exe` in the same interval. The totals exclude the measurement script, GPU work and the desktop compositor. We did not measure the incremental cost of adding a tab to an existing terminal.
- **Whole-PC CPU (%)** = `100 × change in TotalProcessorTime / (elapsed time × 14)`, using the same time units in both parts. We sum the relevant process percentages. The entire machine represents 100%. The separate `systemCpu` field includes all background activity and ranged from 3.8% to 6.4%. These time-based averages can differ from an instantaneous reading in Task Manager.
- **RAM (MiB).** We summed working sets (`WorkingSet64` in bytes divided by 1,048,576) at 0, 5, 10, 15, 20, 25 and 30 seconds, then averaged those seven sums. Shared pages may appear in multiple processes.
- **Savings (%)** = `100 × (1 − mean Taskmon with terminal / mean Task Manager)` for the same two rounds. We average each metric separately before rounding. For example, in Windows Terminal the local split-frame build averaged 0.1766075% CPU versus 0.377383%, a saving of 53.2% or about 0.201 percentage points.

### Results

CPU columns show shares of the whole PC. Positive CPU savings mean lower use by Taskmon. Each RAM pair gives Taskmon including its terminal first, then Task Manager, in MiB.

| Build | Classic CPU | Task Manager CPU | CPU saved | RAM pair | Windows Terminal CPU | Task Manager CPU | CPU saved | RAM pair |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.1.0 | 0.357% | 0.388% | +8.1% | 21.7 / 223.8 | 0.195% | 0.388% | +49.8% | 150.3 / 235.4 |
| 0.2.0 | 0.413% | 0.415% | +0.4% | 30.9 / 224.6 | 0.214% | 0.353% | +39.5% | 161.4 / 235.3 |
| 0.3.0 | 0.418% | 0.426% | +1.7% | 30.9 / 223.9 | 0.225% | 0.349% | +35.6% | 161.2 / 235.5 |
| 0.4.0 | 0.418% | 0.376% | -11.4% | 31.3 / 235.1 | 0.232% | 0.342% | +32.1% | 161.4 / 235.4 |
| 0.5.0 | 0.398% | 0.342% | -16.3% | 31.3 / 235.5 | 0.221% | 0.353% | +37.4% | 161.6 / 235.3 |
| 0.6.0 | 0.409% | 0.379% | -7.8% | 31.2 / 235.6 | 0.253% | 0.357% | +29.2% | 161.7 / 235.4 |
| Local, whole frames | 0.398% | 0.357% | -11.5% | 31.0 / 235.7 | 0.186% | 0.331% | +43.8% | 161.3 / 235.2 |
| **Local, split frames** | 0.318% | 0.390% | +18.6% | 31.0 / 235.7 | 0.177% | 0.377% | +53.2% | 161.1 / 236.0 |

![Whole-PC CPU by version and terminal alongside Task Manager (Spanish)](comparativa-cpu.svg)

The local build alternates graphs and the process list at rest. The whole-frame run uses `--whole-frames` on that same binary. Compared with whole frames, split frames used 20.1% less CPU in the classic console and 5.0% less in Windows Terminal in this sample.

**Limits.** One PC and two rounds per case give a narrow comparison. For example, CPU savings against Task Manager with split frames ranged from 13.0% to 24.5% in the classic console and 48.9% to 56.6% in Windows Terminal. We did not test full screen. Task Manager has additional features, and a CPU comparison alone does not establish total energy use.

[Per-round counters and executable hashes](desktop-benchmark.json) · [Measurement script](../tools/measure-desktop.ps1) · [CPU and RAM savings chart](comparativa-eficiencia.svg) · [Report generator](../tools/render-desktop.py)


# Earlier measurements
Kept as they were written. Conditions changed between them, so do not compare one with another.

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


## Local CPU/catalog revision 5 - 2026-12-27 13:20 CET

Two paired 30-second runs per configuration, 14 logical processors, GPU on; normal general view, no download during measurement. CPU is percentage of one logical CPU; summed working set includes console and active collectors. The background workload was not controlled. Task Manager features differ. No compositor/GPU or expanded CPU view overhead measured. The preceding incomplete run was discarded.

- Core SHA-256: 4C4AF7E6AF4A9C51AEA8366B18AA36BE4391D50A58598FB8C4FD4534D8490557
- Disk SHA-256: BE8861B70A265D1CDC507C5663EEDF69759274D613700C47745C1D40AB0FBAD0
- Network SHA-256: B15B7C975DCA5E724D83A23A7CC59D585FE2698D6BB417BE8D75E1E7A952A065

| Round | Mode | Program | Seconds | CPU (one core %) | RAM MiB | Processes |
|---:|---|---|---:|---:|---:|---:|
| 1 | base | Task Manager | 30.04 | 14.513 | 252.0 | 1 |
| 1 | base | Taskmon + console and active modules | 30.04 | 14.513 | 34.48 | 2 |
| 1 | both | Task Manager | 30.04 | 14.043 | 249.21 | 1 |
| 1 | both | Taskmon + console and active modules | 30.04 | 13.939 | 52.38 | 4 |
| 2 | both | Task Manager | 30.06 | 13.203 | 249.36 | 1 |
| 2 | both | Taskmon + console and active modules | 30.06 | 4.159 | 50.72 | 4 |
| 2 | base | Task Manager | 30.03 | 14.309 | 249.37 | 1 |
| 2 | base | Taskmon + console and active modules | 30.03 | 20.709 | 33.95 | 2 |

Averaged base: 34.215 vs 250.685 MiB (86.4% less RAM); 17.611 vs 14.411 CPU units (22.2% higher). Both-active: 51.55 vs 249.285 MiB (79.3% less RAM); 9.049 vs 13.623 CPU units (33.6% lower). CPU variance is substantial, and the module mode does not imply a causal CPU benefit. Reproduce with tools/measure-modules.ps1 and the signed local module descriptors, using its CatalogDirectory argument.


## Historical official release replays - 2026-12-27 13:32 CET

Each exact release executable was verified against its official SHA-256 asset digest; ZIP checksums were verified for v0.2.0, v0.3.0 and v0.4.0. One paired 30-second measurement per release, the same concurrently open Task Manager, 14 logical processors, GPU configured on, 1 s process interval, modules off, including console host. Seven working-set samples per pair. Background activity varied. These are replay measurements, not measurements recorded on the original release dates.

| Version | Taskmon CPU¹ | Task Manager CPU¹ | Taskmon RAM MiB | Task Manager RAM MiB | Executable SHA-256 |
|---|---:|---:|---:|---:|---|
| v0.2.0 | 20.907% | 20.491% | 33.39 | 249.69 | 602a2959f7f5f6b6cc688ab4405ada2ed4d7d004628ac4f56e3e209bd3057071 |
| v0.3.0 | 16.015% | 15.703% | 33.9 | 250.28 | 5298870778f6d64fa0acc0377c8e73f6e9b40e63e65dfb5a60a4f0ff73f075cf |
| v0.4.0 | 15.759% | 15.03% | 33.76 | 250.57 | 0525b903f06d19dcbd6639e5c419d44b17440ed50bb8d9202ca8cd853eb618b2 |
| v0.6.0 (prerelease) | 13.372% | 14.1% | 32.25 | 251.02 | 63bdb37370e1319e7cb072e680f8fcb0aca593bc768fd8c9e12127dc6f765aac |

¹ Percentage of one logical CPU. Historical 0.1.0, the 0.5.0 candidate, and local current candidate come from the separate measurements above. The version history graph uses relative comparisons within each paired test, not absolute performance rankings. Data: [benchmark-history.json](benchmark-history.json).


## Clean replay, all official releases - Blender paused

Six single paired 30-second trials, same concurrently open Task Manager, one official Taskmon executable at a time (SHA-256 verified), fresh configuration, no optional modules installed, GPU configured on where supported, 1s process polling. Seven working set samples. Earlier measurements under different conditions remain above. One round per historical version, not a causal ranking.

| Version | CPU Taskmon | CPU Windows | RAM Taskmon (MiB) | RAM Windows (MiB) | Executable SHA-256 |
|---|---:|---:|---:|---:|---|
| v0.1.0 | 5.515% | 6.556% | 24.18 | 224.21 | b7d575f8d2498fbd230b46bf6ca46592ccaae56c3d03fae4118283b65356cc74 |
| v0.2.0 | 6.192% | 6.244% | 33.52 | 224.2 | 602a2959f7f5f6b6cc688ab4405ada2ed4d7d004628ac4f56e3e209bd3057071 |
| v0.3.0 | 5.933% | 6.609% | 33.62 | 224.46 | 5298870778f6d64fa0acc0377c8e73f6e9b40e63e65dfb5a60a4f0ff73f075cf |
| v0.4.0 | 6.089% | 7.077% | 33.63 | 224.56 | 0525b903f06d19dcbd6639e5c419d44b17440ed50bb8d9202ca8cd853eb618b2 |
| v0.5.0 | 5.622% | 7.184% | 34.16 | 224.78 | 67b8075ddcf66c30b2a5d5a3993810cf3de4afd6e1fb80863ca4e474fc7fa5e5 |
| v0.6.0 | 5.726% | 6.507% | 34.21 | 225.11 | 63bdb37370e1319e7cb072e680f8fcb0aca593bc768fd8c9e12127dc6f765aac |

The original 0.1.0 lacked GPU metrics. The historical 40.8% CPU saving is our optimization goal, not a universal baseline. The new clean replay and FPS tuning data are included in [benchmark-history.json](benchmark-history.json); preserve both series.
