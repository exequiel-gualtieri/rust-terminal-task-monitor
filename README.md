<div align="center">

<img src="docs/logo.svg" alt="dotop" width="420">

### Task monitor for the terminal, made with Rust

**See what your PC is doing.** An animated process monitor for the Windows terminal, with braille, block and ASCII graphs.

**[Try it in your browser](https://rust-terminal-task-monitor.netlify.app)** · [Español](README.es.md) · [Architecture](docs/architecture.md) · [Contributing](CONTRIBUTING.md)

![The monitor running: CPU, GPU and RAM graphs, process list, selection, sorting and drawing modes](docs/demo.gif)

<sub>The real interface with made-up processes. Replay it with <code>cargo run --example demo</code>.</sub>

</div>

- **Made to be looked at.** Graphs move, bars grow and shrink, and color tells you what is busy before you read a number.
- **Detailed.** 2x4 dots per character. CPU and RAM are sampled four times a second, and the GPU twice.
- **Careful.** Read-only: it never ends other processes or requests administrator rights. No telemetry, and it uses the network only when you download an optional module.
- **No third-party dependencies.** Just Rust and the Windows API.

## Install
Download the `.zip` from the [latest release](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/latest), extract it and open `dotop.exe`. For 64-bit Windows 10 and 11, though it has only been tried on Windows 11. The program is unsigned, so Windows may show a warning the first time.

From 0.7.1 on, GitHub certifies that each download was built from this repository. With [GitHub CLI](https://cli.github.com) you can check it:

```powershell
gh attestation verify dotop.exe --repo exequiel-gualtieri/rust-terminal-task-monitor
```

To build it yourself you need [Rust](https://rustup.rs) 1.82 or later:

```powershell
git clone --recurse-submodules https://github.com/exequiel-gualtieri/rust-terminal-task-monitor.git
cd rust-terminal-task-monitor
cargo build --release
.\target\release\dotop.exe
```

## Use
| Key | Action |
|---|---|
| Arrows, `PgUp` `PgDn` `Home` `End`, wheel | Move through the list |
| `C` `G` `M` `P` `N`, or click a header | Sort by CPU, GPU, RAM, PID or name. Repeat to reverse |
| `F` or `/` | Search by name or PID as you type. `Enter` keeps the result; `Esc` shows the whole list again |
| `E` | Sort by the column that a module adds |
| `+` `-` | Show less or more time in the graphs |
| `S` | Side settings drawer (full-screen in narrow windows). Arrows or clicks; `S` or `Esc` closes it |
| `V` | Switch between the simple CPU/RAM view and the full GPU view; stops GPU sampling when disabled |
| `I`, or click the CPU graph | Every logical processor, speed, caches and uptime |
| `1` to `9`, or click its box | Detailed view of a module, if it has one |
| `Space` | Pause. It also stops reading |
| `Q` `Esc` `Ctrl+C` | Quit |

### Modules
Modules add things to the panel: disk, network and NPU activity, large percentages over the graphs, a battery monitor, and whatever comes next. The program works the same without them and knows none in advance. In Settings (`S`), choose *Available modules* and then the one you want. Each one has a switch, and a bin that asks before removing it (`X` twice does the same).

Each module is a separate program from [its own repository](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules), which is a Git submodule of this one (`modules-src`). Before installing it, dotop checks the signature of its card and the SHA-256 of the file, and it checks the file again every time it starts it. Modules run without administrator rights and stop when you turn them off. If one fails, only that one stops. Nothing is downloaded or updated on its own.

You can write one in any language: it only has to print lines of text. See [how to write a module](docs/modules.md).

### Settings

The Windows color theme uses light blue for CPU, dark blue for RAM and purple for GPU.
Language, colors (night, amber, light or high contrast), graph mode, time shown, motion, reading interval and GPU. Changes show at once and are saved in `dotop.ini`, next to `dotop.exe`. The program creates that file with the default values the first time it opens; you can also edit it by hand or delete it to start over. If the folder is read-only, the settings work but are not kept.

These options win over the file and are not saved:

| Option | Effect |
|---|---|
| `--ascii` | Draw with ASCII only |
| `--lang es` | Spanish |
| `--smooth` | Always 30 frames per second, at about twice the CPU cost |
| `--plain` | Continuous text, no panel. Also used when the output is redirected |
| `--once`, `--samples 1..300` | One or several samples as text |
| `--interval-ms 500..5000` | Time between process samples |
| `--local-modules FOLDER` | Try unsigned modules of your own. Only use a folder you trust |

Each process bar is relative to the largest one in the list, not to 100%. New processes appear in green and fade. Rows stay in place while you scroll.

## Compared with Windows Task Manager

On December 27, 2026, we tested a **local build made before the 0.7.0 release**. Each row compares dotop and its terminal with Task Manager running at the same time.

| Terminal | dotop + terminal CPU | Task Manager CPU | dotop + terminal RAM | Task Manager RAM |
|---|---:|---:|---:|---:|
| Windows Terminal | 0.177% | 0.377% | 161.1 MiB | 236.0 MiB |
| Classic console | 0.318% | 0.390% | 31.0 MiB | 235.7 MiB |

**How we measured.** We ran two 30-second rounds per case on one Windows PC, reversing the order on the second pass. Both windows were visible side by side without overlap. We used the 88 × 30 cell overview with GPU monitoring on, modules off and one process sample per second.

- **Whole-PC CPU.** 100% represents all 14 logical processors. We divided CPU time used during the round by actual elapsed time and by 14, then multiplied by 100.
- **RAM.** We averaged seven working set samples per round, taken every five seconds starting at zero. Summing processes can count shared pages more than once.
- **Scope.** We counted dotop plus either `conhost` or a fresh Windows Terminal session with `OpenConsole`. We excluded GPU work and desktop compositing. The figures are two-round averages. We did not test full screen.

Task Manager offers more features. See the [method and results by version](docs/benchmarks.md) and [individual rounds with SHA256 hashes](docs/desktop-benchmark.json).

## Good to know
- Up to version 0.9.0 the program was called `taskmon`. To keep your settings and modules, extract the new version in the same folder. You can then delete `taskmon.exe` and `taskmon.ini`. Modules keep `taskmon-module-` in their names.
- Up to 2048 processes. Not validated with more than 64 logical processors.
- RAM is the working set, which includes shared memory.
- The process list uses `NtQuerySystemInformation`, which Microsoft may change. There is a fallback.
- In the classic console, fine dots depend on the font. If you see boxes, choose *Blocks* in *Graphs*, in Settings (`S`).
- GPU use is that of the busiest engine (3D, video, copy...), as in Task Manager. With several graphics cards, the busiest one counts, and the memory shown is that of the card with the most. Integrated graphics have no memory of their own, so what they share with the PC is shown. Without GPU counters, the panel leaves it out.
- The repository also has `taskmon-gui.exe`, a native Win32 window without GPU. Development focuses on the terminal.

## Icons and font
dotop brings its own icons and dots, and installs nothing for them. The classic console borrows its font while the panel is open, and Windows Terminal 1.22 or later keeps its drawings in the memory of the window. *Own font* in Settings (`S`) turns both off.

If your Windows Terminal is 1.21, or the PC has no graphics card, there is a fallback. Close all its windows and run `dotop --setup-terminal` once from the classic console. It installs a 37 KB font of symbols for your user, without administrator rights, and adds a *Task Monitor* profile that keeps Cascadia Mono for the letters. `dotop --remove-terminal` undoes it.

## Support
It is free and has no ads. If it is useful to you, you can buy me a coffee on [Ko-fi](https://ko-fi.com/gualtieri) or [PayPal](https://www.paypal.com/paypalme/gualtieridev).

## License
Copyright © 2026 Exequiel Gualtieri. [AGPL-3.0-only](LICENSE), with the additional terms in [NOTICE](NOTICE): keep the credit, mark modified versions as modified and give them another name.
