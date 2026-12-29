**taskmon is now called dotop.** Another process monitor for the terminal already uses the name taskmon, so this one changes its own. It is the same program, and its full name is still Rust Terminal Task Monitor.

- **To update,** extract the `.zip` in the folder where you have `taskmon.exe` and open `dotop.exe`. Your settings are copied to `dotop.ini` and your modules keep working. You can then delete `taskmon.exe` and `taskmon.ini`.
- If you use `taskmon` in scripts or shortcuts, change the name there too.
- **A logo in dots, and a new icon.** The logo is on the screen that asks for a larger window. Turned upside down, it reads the same.
- **Settings:** the names of some modules in Spanish no longer lose their last letter.

Download the `.zip`, extract it and open `dotop.exe`.

For 64-bit Windows 10 and 11. It has only been tried on Windows 11. The program is unsigned, so Windows may show a warning the first time. The `.sha256` file is the checksum of the `.zip`.

GitHub certifies that these files were built from this repository. To check it with [GitHub CLI](https://cli.github.com): `gh attestation verify dotop.exe --repo exequiel-gualtieri/rust-terminal-task-monitor`
