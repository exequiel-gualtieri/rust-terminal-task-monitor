# Architecture

```
windows.rs ──> model.rs ──> tui.rs ──> console.rs ──> terminal
 capture        deltas      drawing     VT, keys
```

| File | Role |
|---|---|
| `src/windows.rs` | Windows calls that read processes, CPU and memory |
| `src/gpu.rs` | Performance counters and memory of the graphics card |
| `src/model.rs` | Turns accumulated times into percentages. No system calls |
| `src/settings.rs` | Settings: values, steps and the text of `taskmon.ini`. No system calls |
| `src/tui.rs` | Panel state, animation and drawing. Produces ANSI text and never calls Windows |
| `src/console.rs` | Console mode, size, keyboard, mouse and output. Restores everything on exit |
| `src/main.rs` | Options, sampling thread and frame loop |
| `src/bin/taskmon-gui.rs` | Separate Win32 window that shares capture and model |
| `tests/console.rs` | Drives the program in a real hidden console |
| `examples/demo.rs` | Tour with made-up data; source of the GIF |
| `examples/simulation/` | The made-up processes, shared by the demo and the website |
| `web/` | Project website, with the panel compiled to WebAssembly |

## Capture
A thread reads every process once per second with a single call to `NtQuerySystemInformation`. It opens no process, so it needs no special rights. If the call fails, it falls back to Toolhelp and `OpenProcess` with the least access.

The thread leaves the latest sample in a single slot. If drawing falls behind, a sample is lost, but samples never pile up. Processes are identified by PID and creation time, so data is not mixed when Windows reuses a PID.

## Graphics card
Another thread reads two Windows performance counters twice per second, about 2 ms each time on the test PC: `GPU Engine` and `GPU Adapter Memory`. They need no special rights. Each card has several engines (3D, video, copy...); the use of an engine is the sum of every process, and the card is as busy as its busiest engine. DXGI only provides the total memory. Integrated graphics have almost none of their own, so the panel shows what they share with the PC.

It has its own thread because opening the counters can take a third of a second. Its graph runs about 0.7 s behind, so it also interpolates between two real readings. If the counters do not exist, the panel leaves the GPU out.

## Animation and cost
Numbers and bars approach their real value exponentially, based on elapsed time. CPU and RAM graphs store a reading every 250 ms and interpolate between two real ones, so they run about 0.3 s behind.

Each frame is compared with the previous one and only the cells that changed are sent. Even so, the main cost is not this program but the console: every repaint costs about the same, whatever its size. Sending half the data saved nothing measurable, while halving the frames halved the CPU. That is why the panel runs at 15 frames per second and goes up to 30 for 1.5 seconds after a key, click or wheel step.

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
