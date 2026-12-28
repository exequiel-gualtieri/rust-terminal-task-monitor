**Large percentages and NPU, as modules.** Download the `.zip`, extract it and open `taskmon.exe`. New since 0.8.0:

- **Modules can show the value of a graph in large characters,** in a division of its panel. The module brings the drawings, also in ASCII, and the program takes the size that fits. The *Large numbers* module uses it for CPU, GPU, RAM and the graphs of other modules.
- **Modules can have a detailed view,** like the one of the CPU: with a click on their box, or with their number. *Battery monitor* uses it for the last 24 hours, the power, the health by month, how long it really lasts and the energy mode.
- **More modules:** disk space, memory, latency, an extra column for the processes and four themes. They also work with 0.8.0.
- **Its own icons and dots, without installing anything.** Graphs have no gaps between their dots, and there are icons drawn for this program. The classic console borrows the font while the panel is open, and Windows Terminal 1.22 or later keeps the drawings in memory.
- **New look:** titles and keys as labels, round corners, and an icon for each part of the panel and each kind of program. In a terminal that cannot draw them, nothing changes. *Own font* in Settings turns it off.
- **Modules can bring their own icons,** as drawings in their own lines. Windows Terminal and the classic console of Windows 11 keep them in memory.
- **The *Icons* module is now part of the program,** so it can be removed. It installed a font, and could replace it while Windows Terminal was using it. `taskmon --remove-terminal` clears what it left.
- **NPU module.** Its use and memory in a graph of its own. It works without this update.
- **New CPU view** (`I`, or a click on the CPU graph): one grid of equal cells, a table with the facts in the space left over, a tint that shows the busy processors at a glance, and four readings per second instead of one. `+` and `-` change the time.
- **Real speed of the CPU** on its graph, with turbo.
- **One place for settings.** Those of the modules go with the rest, speeds can be read in MiB/s or Mbit/s everywhere, and the style of the graphs is chosen only there: `A` and `D` are no longer needed.
- **The boxes of the modules follow the columns of the graphs.**
- **Bars in dots** when the graphs are in braille.
- **The GPU no longer counts other devices.** Windows keeps the NPU in the same counters, so its load could be shown as graphics load.
- **Trying your own modules** with `--local-modules` no longer forgets which installed ones were on.

For 64-bit Windows 10 and 11. It has only been tried on Windows 11. The program is unsigned, so Windows may show a warning the first time. The `.sha256` file is the checksum of the `.zip`.

GitHub certifies that these files were built from this repository. To check it with [GitHub CLI](https://cli.github.com): `gh attestation verify taskmon.exe --repo exequiel-gualtieri/rust-terminal-task-monitor`
