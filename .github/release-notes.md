**Modules are now truly independent.** Download the `.zip`, extract it and open `taskmon.exe`. New since 0.7.1:

- **Any module, without a new version of the program.** Settings (`S`) shows whatever is in the list of modules, with its name and description. The program no longer knows any of them in advance.
- **Modules can do more:** large graphs next to CPU, GPU and RAM, values with a small graph, facts on the existing graphs, a column to sort by, icons, color themes, their own settings, and actions that run only when you choose them.
- **Icons module.** Icons for the panel and well-known programs, with Microsoft's Cascadia Mono NF font, in the classic console and in Windows Terminal. Only taskmon uses the font, and turning the module off removes it.
- **It opens on any PC.** Up to 0.7.1 it needed the Visual C++ runtime, and without it the program did not open.
- **Make your own.** [How to write a module](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/blob/main/docs/modules.md), and `--local-modules FOLDER` to try it.

If you had the disk or network module, choose *Available modules* and then *Reinstall*: the new versions are separate downloads.

For 64-bit Windows 10 and 11. It has only been tried on Windows 11. The program is unsigned, so Windows may show a warning the first time. The `.sha256` file is the checksum of the `.zip`.

GitHub certifies that these files were built from this repository. To check it with [GitHub CLI](https://cli.github.com): `gh attestation verify taskmon.exe --repo exequiel-gualtieri/rust-terminal-task-monitor`
