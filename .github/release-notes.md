**Modules are easier to handle, and can draw large numbers in full detail.** The program is now simply called dotop, also in its title.

- **Settings:** each module has a switch, a download button and a bin. The bin asks before it removes anything. In windows that cannot keep drawings, such as Windows Terminal before 1.22, they are still words.
- **The whole description of a module** is now in a box at the bottom. Long ones used to be cut.
- **Large numbers:** they are aligned to the right, so they no longer move when a digit comes or goes, and there is a line between them and the title.
- **For those who write modules:** `tile` and `figure` draw the large numbers cell by cell, in up to three sizes, and `glow` puts light behind them. They are in `docs/modules.md`. Modules made for earlier versions work the same.

To update, extract the `.zip` in the folder where you have dotop. If you come from `taskmon`, your settings are copied to `dotop.ini` and your modules keep working.

Download the `.zip`, extract it and open `dotop.exe`.

For 64-bit Windows 10 and 11. It has only been tried on Windows 11. The program is unsigned, so Windows may show a warning the first time. The `.sha256` file is the checksum of the `.zip`.

GitHub certifies that these files were built from this repository. To check it with [GitHub CLI](https://cli.github.com): `gh attestation verify dotop.exe --repo exequiel-gualtieri/rust-terminal-task-monitor`
