# Benchmarks

Comparison with Windows Task Manager on December 27, 2026. All of it is from version 0.1.0, which did not read the GPU. Everything measured is here, including the runs this program did not win.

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
