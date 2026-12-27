<div align="center">

# Rust Terminal Task Monitor

**See what your PC is doing.** An animated process monitor for the Windows terminal, with braille, block and ASCII graphs.

**[Try it in your browser](https://rust-terminal-task-monitor.netlify.app)** · [Español](README.es.md) · [Architecture](docs/architecture.md) · [Contributing](CONTRIBUTING.md)

![The monitor running: CPU and RAM graphs, process list, selection, sorting and drawing modes](docs/demo.gif)

<sub>The real interface with made-up processes. Replay it with <code>cargo run --example demo</code>.</sub>

</div>

- **Made to be looked at.** Graphs move, bars grow and shrink, and color tells you what is busy before you read a number.
- **Detailed.** 2x4 dots per character, with CPU and RAM sampled four times a second.
- **Careful.** Read-only: it never ends processes, asks for administrator rights, uses the network or writes to disk.
- **No third-party dependencies.** Just Rust and the Windows API.

## Install
For 64-bit Windows 10 and 11. Download the `.zip` from the [latest release](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/latest), extract it and open `taskmon.exe`. The programs are unsigned, so Windows may show a warning the first time.

To build it yourself you need [Rust](https://rustup.rs) 1.82 or later:

```powershell
git clone https://github.com/exequiel-gualtieri/rust-terminal-task-monitor.git
cd rust-terminal-task-monitor
cargo build --release
.\target\release\taskmon.exe
```

## Use
| Key | Action |
|---|---|
| Arrows, `PgUp` `PgDn` `Home` `End`, wheel | Move through the list |
| `C` `M` `P` `N`, or click a header | Sort by CPU, RAM, PID or name. Repeat to reverse |
| `G` | Switch between fine dots and blocks |
| `+` `-` | Show less or more time in the graphs |
| `Space` | Pause |
| `A` | ASCII only |
| `L` | English or Spanish |
| `Q` `Esc` `Ctrl+C` | Quit |

| Option | Effect |
|---|---|
| `--ascii` | Start in ASCII mode |
| `--lang es` | Start in Spanish |
| `--smooth` | Always 30 frames per second, at about twice the CPU cost |
| `--plain` | Continuous text, no panel. Also used when the output is redirected |
| `--once`, `--samples 1..300` | One or several samples as text |
| `--interval-ms 500..5000` | Time between process samples |

Each process bar is relative to the largest one in the list, not to 100%. New processes appear in green and fade. Rows stay in place while you scroll.

## Compared with Windows Task Manager
| | CPU, share of one core | Memory |
|---|---|---|
| Windows Task Manager | 8.6 to 9.5% | 230 MB |
| This monitor, **including the console that draws it** | 5.0 to 5.6% | 24 MB |

Both ran at the same time on one PC with 14 logical processors, on December 27, 2026: two 40-second tests for CPU, and separate tests for memory (working set). The panel ran in the classic Windows console at 15 frames per second, its normal pace; it goes up to 30 while you use it. GPU and desktop compositing were not measured, and Task Manager does much more than this program. Results change a lot with the state of the PC, so measure yours with `tools\measure-cost.cmd`.

All the results, including the ones where Task Manager wins: [docs/benchmarks.md](docs/benchmarks.md).

## Good to know
- Up to 2048 processes. Not validated with more than 64 logical processors.
- RAM is the working set, which includes shared memory.
- The process list uses `NtQuerySystemInformation`, which Microsoft may change. There is a fallback.
- In the classic console, fine dots depend on the font. If you see boxes, press `G`.
- The repository also has `taskmon-gui.exe`, a native Win32 window. Development focuses on the terminal.

## License
Copyright © 2026 Exequiel Gualtieri. [AGPL-3.0-only](LICENSE), with the additional terms in [NOTICE](NOTICE): keep the credit, mark modified versions as modified and give them another name.
