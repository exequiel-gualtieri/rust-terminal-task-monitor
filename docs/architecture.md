# Architecture

```
windows.rs ──> model.rs ──> tui.rs ──> console.rs ──> terminal
 capture        deltas      drawing     VT, keys
```

| File | Role |
|---|---|
| `src/windows.rs` | Windows calls that read processes, CPU and memory |
| `src/model.rs` | Turns accumulated times into percentages. No system calls |
| `src/tui.rs` | Panel state, animation and drawing. Produces ANSI text and never calls Windows |
| `src/console.rs` | Console mode, size, keyboard, mouse and output. Restores everything on exit |
| `src/main.rs` | Options, sampling thread and frame loop |
| `src/bin/taskmon-gui.rs` | Separate Win32 window that shares capture and model |
| `examples/demo.rs` | Tour with made-up data; source of the GIF |
| `examples/simulation/` | The made-up processes, shared by the demo and the website |
| `web/` | Project website, with the panel compiled to WebAssembly |

## Capture
A thread reads every process once per second with a single call to `NtQuerySystemInformation`. It opens no process, so it needs no special rights. If the call fails, it falls back to Toolhelp and `OpenProcess` with the least access.

The thread leaves the latest sample in a single slot. If drawing falls behind, a sample is lost, but samples never pile up. Processes are identified by PID and creation time, so data is not mixed when Windows reuses a PID.

## Animation and cost
Numbers and bars approach their real value exponentially, based on elapsed time. Graphs store a reading every 250 ms and interpolate between two real ones, so they run about 0.3 s behind.

Each frame is compared with the previous one and only the cells that changed are sent. Even so, the main cost is not this program but the console: every repaint costs about the same, whatever its size. Sending half the data saved nothing measurable, while halving the frames halved the CPU. That is why the panel runs at 15 frames per second and goes up to 30 for 1.5 seconds after a key, click or wheel step.

## Drawing modes
| Mode | Resolution per cell | Needs |
|---|---|---|
| Fine | 2x4 dots | A font with braille |
| Blocks | 1x2 pixels with blended color | Nothing special |
| ASCII | One of five intensities | Nothing |

In the classic console the program checks whether the font has braille before choosing. Modern terminals look for the character in other fonts.

## Window manifest
`build.rs` writes a minimal `.res` with `app.manifest` and passes it to the MSVC linker, with no extra tools or crates. Other linkers do not embed it.

## Rebuilding the GIF
```
cargo run --release --example demo -- frames.txt
python tools/make_gif.py frames.txt CascadiaMono.ttf
```
