# Architecture

```
windows.rs ──> model.rs ──> tui.rs ──> console.rs ──> terminal
 capture        deltas      drawing     VT, keys
```

| File | Role |
|---|---|
| `src/windows.rs` | Windows calls that read processes, CPU and memory |
| `src/gpu.rs` | Performance counters and memory of the graphics card |
| `src/cpu_detail.rs` | Data of the CPU view: each logical processor, speed, caches. Only read while it is open |
| `src/module_catalog.rs`, `src/catalog_refresh.rs` | Signed list of optional modules |
| `src/module_download.rs` | Download and checks of a module |
| `src/module_host.rs` | Starts, reads and stops the modules |
| `src/model.rs` | Turns accumulated times into percentages. No system calls |
| `src/settings.rs` | Settings: values, steps and the text of `taskmon.ini`. No system calls |
| `src/tui.rs` | Panel state, animation and drawing. Produces ANSI text and never calls Windows |
| `src/console.rs` | Console mode, size, keyboard, mouse and output. Restores everything on exit |
| `src/main.rs` | Options, sampling thread and frame loop |
| `src/bin/taskmon-gui.rs` | Separate Win32 window that shares capture and model |
| `tests/console.rs` | Drives the program in a real hidden console |
| `examples/demo.rs` | Tour with made-up data; source of the GIF |
| `examples/simulation/` | The made-up processes, shared by the demo and the website |
| `modules-src/` | Git submodule with the code and catalog of the modules |
| `web/` | Project website, with the panel compiled to WebAssembly |

## Capture
A thread reads every process once per second with a single call to `NtQuerySystemInformation`. It opens no process, so it needs no special rights. If the call fails, it falls back to Toolhelp and `OpenProcess` with the least access.

The thread leaves the latest sample in a single slot. If drawing falls behind, a sample is lost, but samples never pile up. Processes are identified by PID and creation time, so data is not mixed when Windows reuses a PID.

## Graphics card
Another thread reads two Windows performance counters twice per second, about 2 ms each time on the test PC: `GPU Engine` and `GPU Adapter Memory`. They need no special rights. Each card has several engines (3D, video, copy...); the use of an engine is the sum of every process, and the card is as busy as its busiest engine. DXGI only provides the total memory. Integrated graphics have almost none of their own, so the panel shows what they share with the PC.

It has its own thread because opening the counters can take a third of a second. Its graph runs about 0.7 s behind, so it also interpolates between two real readings. If the counters do not exist, the panel leaves the GPU out.

## Optional modules
Each module is a separate program that writes one line per second with its reading. The panel starts it without a window, without the user's environment variables, and stops it when it is turned off or on exit. A line that is too long or does not follow the format stops the module.

Nothing uses the network until the user asks for it in Settings. Then:
1. The catalog of that module is downloaded from the modules repository. It is one line with the version and SHA-256, and an ECDSA P-256 signature. The public key is inside the program.
2. If the signature is right, the file is downloaded over HTTPS from the releases of that repository. No other address is accepted.
3. It is installed only if its SHA-256 matches. It is checked again before every start.

"Refresh module list" only reads which modules exist; it installs nothing. Modules have their own versions, so they can be updated without a new version of the program.

## Animation and cost
Numbers and bars approach their real value exponentially, based on elapsed time. CPU and RAM graphs store a reading every 250 ms and interpolate between two real ones, so they run about 0.3 s behind.

Each frame is compared with the previous one and only the cells that changed are sent. Even so, most of the cost is not this program but the console. The classic console joins all the changes of a frame in a single rectangle and repaints everything inside. Graphs move at the top and bars at the bottom, so changing 3% of the cells repainted 80% of the window.

That is why, at rest, graphs and list go in different frames: of every three, two carry graphs and one the list. There are 15 per second. For 1.5 seconds after a key, click or wheel step, and always with `--smooth`, whole frames are sent 30 times per second. The settings drawer and the CPU view cross both areas, so they also use whole frames. `--whole-frames` turns the split off, only to compare costs.

## Settings
`main.rs` reads `taskmon.ini` when the panel opens, or creates it with the defaults. Unknown or invalid values keep their default. A change is written one second later, or on exit, so going through several values writes once. Command line options change the running settings but only what you change in the panel reaches the file. A file that exists but cannot be read is never overwritten. Text mode does not use the file.

Hiding the GPU also stops reading it and closes its counters.

## Drawing modes
| Mode | Resolution per cell | Needs |
|---|---|---|
| Fine | 2x4 dots | A font with braille |
| Blocks | 1x2 pixels with blended color | Nothing special |
| ASCII | One of five intensities | Nothing |

In the classic console the program checks whether the font has braille before choosing. Modern terminals look for the character in other fonts.

## Icon and manifest
`build.rs` writes minimal `.res` files with `assets/taskmon.ico` and `app.manifest` and passes them to the MSVC linker, with no extra tools or crates. Other linkers do not embed them. The manifest is only for the window.

## Rebuilding the GIF
```
cargo run --release --example demo -- frames.txt
python tools/make_gif.py frames.txt CascadiaMono.ttf
```
