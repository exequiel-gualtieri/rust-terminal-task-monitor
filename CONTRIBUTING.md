# Contributing

Bug reports, ideas and small changes are welcome, in English or Spanish.

**Reporting a bug.** Include your Windows version, terminal, window size and the steps to repeat it. Before posting a screenshot, check that your process names reveal nothing private.

**Proposing a change**

Clone with `git clone --recurse-submodules`; the tests need the modules catalog. Changes to the modules go in [their repository](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules).

1. `cargo test` must pass on Windows. `tests/console.rs` opens the program in a hidden console and sends it keys, clicks and `Ctrl+C`, with its settings in a temporary folder.
2. If you change the drawing, check `cargo run --example demo` in the three modes (`D` and `A`).
3. Every `unsafe` block needs a `SAFETY` comment explaining why it is correct.
4. Your contribution is published under the project's license, AGPL-3.0-only with the terms in `NOTICE`.

**Principles**
- Read-only. No features that end or change processes.
- No dependencies and no telemetry.
- No network, except to download an optional module when the user asks. Besides those modules, `taskmon.ini` is the only file it writes.
- Motion must represent real data.
