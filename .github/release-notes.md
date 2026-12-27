**Less CPU, more to look at.** Download the `.zip`, extract it and open `taskmon.exe`. New since 0.4.0:

- **Search.** Press `F` and type part of a name or a PID. The list is filtered as you type; `Esc` brings everything back.
- **Cheaper at rest.** Graphs and list are now drawn in separate frames, so the console repaints less. In the classic console it used about 20% less CPU than drawing them together, on the test PC.
- **CPU view.** Click the CPU graph, or press `I`, to see every logical processor, the average speed, caches, threads and uptime.
- **Optional modules.** Disk and network activity. You download them from Settings (`S`); each one is checked against a signed catalog before it runs. Nothing is downloaded unless you ask.
- **Pause stops reading.** `Space` now also stops sampling.
- **Settings rearranged**, with everything that can be monitored in one place.

It opens in the terminal you prefer: Windows Terminal draws with the graphics card and needs less CPU; the classic console needs less memory. [All the measurements](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/blob/main/docs/benchmarks.md).

For 64-bit Windows 10 and 11. It has only been tried on Windows 11. The program is unsigned, so Windows may show a warning the first time. The `.sha256` file is the checksum of the `.zip`.

GitHub certifies that these files were built from this repository. To check it with [GitHub CLI](https://cli.github.com): `gh attestation verify taskmon.exe --repo exequiel-gualtieri/rust-terminal-task-monitor`
