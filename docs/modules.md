# How to write a module

A module is a program that prints lines of text. taskmon starts it, reads its output and draws it with the style of the panel. It can be written in any language, and taskmon does not need to know it.

[examples/module.rs](../examples/module.rs) uses every hook. To try it:

```powershell
cargo build --release --example module
mkdir mine
copy target\release\examples\module.exe mine\taskmon-module-hello.exe
taskmon --local-modules mine
```

The file must be called `taskmon-module-ID.exe`. The identifier has up to 32 lowercase letters, digits and hyphens, and starts with a letter. A folder given with `--local-modules` runs its modules without checking any signature, so only use one you trust.

## How it is started

| Arguments | When |
|---|---|
| `run --lang en --host 1234` | While the module is on. It keeps printing until it is stopped |
| `off --lang en --host 1234` | The user has turned it off or removed it, and it had said `undo`. It undoes what outlives taskmon, prints a `note` if needed and ends |
| `do ACTION --lang en --host 1234` | The user has chosen one of its actions. It does it, prints a `note` and ends |

`--lang` is `en` or `es`. `--host` is the PID of taskmon. Ignore arguments you do not know: later versions may add more. The current folder is the one of the module. Only these environment variables are given, when they exist: `SystemRoot`, `WINDIR`, and `WT_SESSION`, `WT_PROFILE_ID` and `TERM_PROGRAM`, which tell the terminal.

taskmon stops the module when it is turned off, when the panel is paused and on exit, and starts it again after an action or a change of language. To stop it, taskmon closes its standard input: read it in a thread and, when it ends, undo what you did and exit. After one second it is ended by force. A module that has said `keep` is not stopped by a pause.

Settings chosen by the user come as `--option KEY=VALUE`, one for each. taskmon keeps them in `taskmon.ini`, shows them in Settings and starts the module again when one changes. If an option is missing, use its first value.

## What it prints

UTF-8, one message per line, up to 256 bytes each. The first line must be `TASKMON/2 ID`, within 8 seconds. Then, in any order:

| Line | Effect |
|---|---|
| `name English\|Spanish` | Name, up to 20 characters. Only for local modules: published ones use their signed card |
| `about English\|Spanish` | Description, up to 120 characters. Same as above |
| `data SLOT label\|value` | A value in the box of the module, or on its line if the window is low. SLOT goes from 0 to 7 |
| `data SLOT label\|value\|PERCENT` | The same with a small graph, from 0 to 100 |
| `data SLOT` | Removes that value |
| `graph SLOT title\|value\|PERCENT\|note\|COLOR` | A large graph next to CPU, GPU and RAM. SLOT is 0 or 1. The note and the color (like `7ad1c4`) are optional. Without room, it is shown as one more value |
| `graph SLOT` | Removes it |
| `column TITLE` | Adds a column to the process list. One module at a time, and only if there is room |
| `cell PID text\|NUMBER` | Text of a process in that column, up to 9 characters. With a number, which is optional, the column has bars and can be sorted (`E`, or a click) |
| `show` | Shows all the cells sent since the last `show` |
| `detail cpu text` | One more fact on the graph of the CPU, up to 24 characters. Also `gpu` and `ram`. Without text, it goes away |
| `icon KEY symbol` | Symbol for `cpu`, `gpu`, `ram`, `process`, `module:ID` or `exe:name.exe`. One character of the private area (U+E000 to U+F8FF), an arrow, a shape or a star |
| `option KEY label\|value=Text\|value=Text` | A setting under the module, with 2 to 12 values. The first one is the default. Values use letters, digits, `.`, `-` and `_` |
| `theme KEY English\|Spanish\|COLORS` | A theme for the list of colors: 17 colors like `7ad1c4` separated by commas, in this order: background, panel, line, text, muted text, accent, selection, new process, 3 for CPU, 3 for GPU and 3 for RAM, from low to high load |
| `action KEY label` | An option under the module in Settings, up to 34 characters. It runs only when the user chooses it |
| `note text` | A short message under the module |
| `undo` | When the user turns it off, taskmon calls it once more with `off` |
| `reopen` | What it has done is only seen in a new window. taskmon opens again by itself, but only if the user has just turned the module on or chosen one of its actions |
| `keep` | What it has said stays valid. The module may end now |

If the module does not say `keep`, it must print something at least every 5 seconds or its values are shown as `--`. Unknown words are ignored, so a new module still works with an older taskmon. A known word with a wrong format stops the module.

Characters that could control the terminal or take two cells are replaced with `?`.

## What it can and cannot change
A module adds to the program or improves what is there, and everything goes back when it is turned off. It cannot remove or cover what the program or another module shows. When two modules want the same place, the first one in the list has it, except the facts of a graph, which are shown together.

If something does not exist on a PC, the module should print nothing about it, as the program does with the GPU panel when there is no graphics card.

## What a module should not do
- Change anything its description does not say.
- Leave things behind: whatever it installs must go away when it is turned off. Use `undo`.
- Ask for administrator rights or use the network without saying so in its description.

## How it is published
Modules in the list come from the [modules repository](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules) and are signed by its owner. To propose one, open an issue there. Its card is `catalog/v2/ID.txt`, with two lines:

```
TASKMON-CATALOG/2 ID VERSION SHA256 name-en|name-es|about-en|about-es
SIGNATURE
```

The signature is ECDSA P-256 over the first line, in hexadecimal. A new module appears in the list of every taskmon from 0.8.0 on, without updating it.
