<div align="center">

# Rust Terminal Task Monitor

**See what your PC is doing.** An animated process monitor for the Windows terminal, with braille, block and ASCII graphs.

**[Try it in your browser](https://rust-terminal-task-monitor.netlify.app)** · [Español](README.es.md) · [Architecture](docs/architecture.md) · [Contributing](CONTRIBUTING.md)

![The monitor running: CPU, GPU and RAM graphs, process list, selection, sorting and drawing modes](docs/demo.gif)

<sub>The real interface with made-up processes. Replay it with <code>cargo run --example demo</code>.</sub>

</div>

- **Made to be looked at.** Graphs move, bars grow and shrink, and color tells you what is busy before you read a number.
- **Detailed.** 2x4 dots per character. CPU and RAM are sampled four times a second, and the GPU twice.
- **Careful.** Read-only: it never ends other processes or requests administrator rights. No background network activity or telemetry; downloads occur only when you request an official optional module.
- **No third-party dependencies.** Just Rust and the Windows API.

## Install
Windows 10/11 x64 target (Windows 10 still needs a real-device validation). Download the portable EXE from the [0.6.0 preview](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/tag/v0.6.0) and open it. The [latest stable release](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/latest) remains available as a ZIP. The executables are not Authenticode-signed; Windows may warn on first run.

To build it yourself you need [Rust](https://rustup.rs) 1.82 or later:

```powershell
git clone --recurse-submodules https://github.com/exequiel-gualtieri/rust-terminal-task-monitor.git
cd rust-terminal-task-monitor
cargo build --release
.\target\release\taskmon.exe
```

## Use
| Key | Action |
|---|---|
| Arrows, `PgUp` `PgDn` `Home` `End`, wheel | Move through the list |
| `C` `G` `M` `P` `N`, or click a header | Sort by CPU, GPU, RAM, PID or name. Repeat to reverse |
| `D` | Switch between fine dots and blocks |
| `+` `-` | Show less or more time in the graphs |
| `S` | Side settings drawer (full-screen in narrow windows). Arrows or clicks; `S` or `Esc` closes it |
| `V` | Switch between the simple CPU/RAM view and the full GPU view; stops GPU sampling when disabled |
| `Space` | Pause |
| `A` | ASCII only |
| `Q` `Esc` `Ctrl+C` | Quit |

### Optional modules (0.6.0 preview)

In Settings (S), select Disk or Network and Download. The progress bar shows actual downloaded bytes. Modules are published separately in the [module repository](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules), linked as a Git submodule. The core verifies the signed protocol-1 catalog using an embedded public key, then verifies SHA-256 before installation and activation. No background network access. The collectors stop when disabled; select Uninstall to remove their local files, then Download to obtain the current compatible release. GPU remains built in. There are no reports, packet capture, or added privileges.

The core release contains only the portable EXE. The module versions and protocol are independent of the core version. The 0.5.0 preview remains available with its original pinned assets; it cannot consume a new catalog. The measurements below are from 0.5.0, not a fresh 0.6.0 benchmark.

### Settings

The Windows color theme uses light blue for CPU, dark blue for RAM and purple for GPU.
Language, colors (night, amber, light or high contrast), graph mode, time shown, motion, reading interval and GPU. Changes show at once and are saved in `taskmon.ini`, next to `taskmon.exe`. The program creates that file with the default values the first time it opens; you can also edit it by hand or delete it to start over. If the folder is read-only, the settings work but are not kept.

These options win over the file and are not saved:

| Option | Effect |
|---|---|
| `--ascii` | Draw with ASCII only |
| `--lang es` | Spanish |
| `--smooth` | Always 30 frames per second, at about twice the CPU cost |
| `--plain` | Continuous text, no panel. Also used when the output is redirected |
| `--once`, `--samples 1..300` | One or several samples as text |
| `--interval-ms 500..5000` | Time between process samples |

Each process bar is relative to the largest one in the list, not to 100%. New processes appear in green and fade. Rows stay in place while you scroll.

## Compared with Windows Task Manager

Version 0.5.0 release candidate (`module-preview`, no downloads during measurement), two 30-second paired runs per mode, December 27, 2026:

| Configuration | Taskmon RAM | Task Manager RAM | RAM reduction | Taskmon CPU¹ | Task Manager CPU¹ | CPU reduction |
|---|---:|---:|---:|---:|---:|---:|
| Core (CPU/RAM/GPU) | 32.9 MiB | 217.7 MiB | 84.9% | 17.16% | 19.52% | 12.1% |
| Disk + Network active | 49.1 MiB | 218.4 MiB | 77.5% | 16.25% | 19.57% | 17.0% |

¹ Percentage of one logical CPU. Taskmon includes its console host and both module processes when active; RAM is the summed mean working set (shared pages may be counted twice). One PC, 14 logical CPUs, GPU monitoring on, normal 15 FPS idle, Windows Task Manager open concurrently. Background workload varied; the two modes are separate measurements, not evidence that modules reduce CPU. Not equivalent feature sets, and compositor/GPU work is not included. Reproduce with `tools\measure-modules.ps1` using the pinned candidate binaries.

All the results, including the ones where Task Manager wins: [docs/benchmarks.md](docs/benchmarks.md).

## Good to know
- Up to 2048 processes. Not validated with more than 64 logical processors.
- RAM is the working set, which includes shared memory.
- The process list uses `NtQuerySystemInformation`, which Microsoft may change. There is a fallback.
- In the classic console, fine dots depend on the font. If you see boxes, press `D`.
- GPU use is that of the busiest engine (3D, video, copy...), as in Task Manager. With several graphics cards, the busiest one counts, and the memory shown is that of the card with the most. Integrated graphics have no memory of their own, so what they share with the PC is shown. Without GPU counters, the panel leaves it out.
- The repository also has `taskmon-gui.exe`, a native Win32 window without GPU. Development focuses on the terminal.

## License
Copyright © 2026 Exequiel Gualtieri. [AGPL-3.0-only](LICENSE), with the additional terms in [NOTICE](NOTICE): keep the credit, mark modified versions as modified and give them another name.
