# How to write a module

A module is a program that prints lines of text. dotop starts it, reads its output and draws it with the style of the panel. It can be written in any language, and dotop does not need to know it.

[examples/module.rs](../examples/module.rs) uses every hook. To try it:

```powershell
cargo build --release --example module
mkdir mine
copy target\release\examples\module.exe mine\taskmon-module-hello.exe
dotop --local-modules mine
```

The file must be called `taskmon-module-ID.exe`. The identifier has up to 32 lowercase letters, digits and hyphens, and starts with a letter. A folder given with `--local-modules` runs its modules without checking any signature, so only use one you trust.

## How it is started

| Arguments | When |
|---|---|
| `run --lang en --host 1234 --units bytes` | While the module is on. It keeps printing until it is stopped |
| `off`, and the same | The user has turned it off or removed it, and it had said `undo`. It undoes what outlives dotop, prints a `note` if needed and ends |
| `do ACTION`, and the same | The user has chosen one of its actions. It does it, prints a `note` and ends |

`--lang` is `en` or `es`. `--host` is the PID of dotop. `--units` is how the user wants to read speeds: `bytes` (3.4 MiB/s) or `bits` (28.5 Mbit/s); it is missing before 0.9.0. `--dotop` is the version of dotop; it is missing before `tile` and `figure` existed. Ignore arguments you do not know: later versions may add more. The current folder is the one of the module. Only these environment variables are given, when they exist: `SystemRoot`, `WINDIR`, and `WT_SESSION`, `WT_PROFILE_ID` and `TERM_PROGRAM`, which tell the terminal.

dotop stops the module when it is turned off, when the panel is paused and on exit, and starts it again after an action or a change of language. To stop it, dotop closes its standard input: read it in a thread and, when it ends, undo what you did and exit. After one second it is ended by force. A module that has said `keep` is not stopped by a pause.

Settings chosen by the user come as `--option KEY=VALUE`, one for each. dotop keeps them in `dotop.ini`, shows them in Settings and starts the module again when one changes. If an option is missing, use its first value.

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
| `glyph SIZE CHARACTER ROWS` | A drawing of a character for the large values. SIZE goes from 0, the smallest, to 2. ROWS has up to 12 rows of up to 12 dots separated by `/`, with `#` for a dot and `.` for a gap, like `.#./##./.#./###`. Dots are square: two rows take one line, so an even number of rows looks centered. With graphs in braille, dotop draws each one with four smaller dots and rounds the corners |
| `ascii SIZE CHARACTER ROWS` | The same for the ASCII style, with text. ROWS has up to 8 rows of up to 12 characters separated by `,`, like ` _ ,\| \|,\|_\|` for a zero. Spaces count |
| `tile NAME DOTS` | A cell of 16 of 32 dots for the large values, up to 128 of them, but the window has 96 places in all, for the icons too: use the same cell in many characters. DOTS are the rows in hexadecimal, from the top and without separators: 128 digits |
| `figure SIZE CHARACTER CELLS` | Which of those cells make a character, up to 6 of 6. SIZE goes from 0, the smallest, to 2, and each one should have its own cells, as only those of the size on the screen take a place: names separated by commas, with `/` between rows and `-` for an empty one, like `a,b,a/c,-,c/a,b,a`. The cells go first. Used instead of `glyph` where the window keeps drawings, so send both |
| `large PLACES` | Shows the value of those graphs with the drawings, in a division of the panel at its top left corner, instead of next to the title. PLACES are `cpu`, `gpu`, `ram` and `modules`, separated by spaces. dotop takes the largest size that fits. All the digits have to be drawn; other characters without a drawing, such as `%`, are ordinary text. Without places, it stops |
| `card SLOT title\|text\|text\|PERCENT` | What matters most in the detailed view of the module: a title and two lines. With a percent, which is optional, the second line is a bar. SLOT goes from 0 to 5 |
| `glow PERCENT` | Light behind the large values, in the color of their graph, from 0, which is none, to 100. Not used with the ASCII style |
| `chart SLOT title\|value\|TOP,...,BOTTOM\|label,label\|40,50+,60-\|normal,plus,minus` | A history for the detailed view of the module: up to 64 levels from 0 to 100, from the oldest to the latest: fewer than 32 are separate bars, and more are a line. SLOT goes from 0 to 3. The scale has up to five texts, spread from top to bottom, and the labels go below, spread. A level with `+` or `-` has another color, and the last part, which is optional, says what each one is |
| `trend SLOT 40,45,50` | A line over the chart with that SLOT, after it |
| `group SLOT title` | A box for eight facts: 0 has the facts 0 to 7, 1 the 8 to 15, up to 3. Without groups, or without room, the facts are a single table |
| `fact SLOT label\|value` | A line of the table of that view. SLOT goes from 0 to 31. Without the rest, it goes away |
| `drawing NAME DOTS` | An icon of the module, up to 256 of them. DOTS are the rows in hexadecimal, from the top and without separators: 144 digits for 24 of 24 dots, or 36 for 12 of 12, which are drawn twice as large. One dot is one bit, on or off: the color is that of the theme |
| `symbol S` | Icon of the module itself, before its name. `@NAME` for one of its drawings, or one character: from the list below, an arrow, a shape or another symbol that takes one cell |
| `icon KEY S` | Icon for `cpu`, `gpu`, `ram`, `process`, `module:ID` or `exe:name.exe`, instead of ours. S as in `symbol` |
| `label LEFT RIGHT JOIN` | Draws the titles and the keys of the program as labels, with these three symbols: the two ends, and what goes between a key and what it does. They need a font that has them, as `icon` does. Not used with the ASCII style |
| `corners ╭ ╮ ╰ ╯` | Corners of all the boxes: top left, top right, bottom left and bottom right. Not used with the ASCII style |
| `option KEY label\|value=Text\|value=Text` | One more setting of the program while the module is on, with 2 to 12 values. It goes with the rest, not under the module, so its label has to be clear on its own. The first one is the default. Values use letters, digits, `.`, `-` and `_` |
| `theme KEY English\|Spanish\|COLORS` | A theme for the list of colors: 17 colors like `7ad1c4` separated by commas, in this order: background, panel, line, text, muted text, accent, selection, new process, 3 for CPU, 3 for GPU and 3 for RAM, from low to high load |
| `action KEY label` | An option under the module in Settings, up to 34 characters. It runs only when the user chooses it |
| `note text` | A short message under the module |
| `undo` | When the user turns it off, dotop calls it once more with `off` |
| `keep` | What it has said stays valid. The module may end now |

dotop has its own symbols, drawn for it in `tools/make-font.py`, and already uses them for its panels, its keys and the well-known programs. Say yours with `symbol`. With `icon`, `label` and `corners`, a module can change them. dotop shows only what the window can draw, so nobody sees empty boxes.

- **Classic console.** All of them, with the font that dotop lends to the window while it is open.
- **Windows Terminal 1.22 or later.** All of them. dotop sends its drawings to the window, which keeps them in memory. Without a graphics card, only labels (U+E0B6, U+E0B4 and U+E0B0) and corners, as in version 1.21.
- **Other terminals.** None of them. Ordinary characters, such as `★`, are always shown.

The drawings of the modules need no font either: the window keeps them in memory, in Windows Terminal 1.22 or later and in the classic console of Windows 11. It has room for 35 different icons on the screen at once, ours included, and for 48 of the modules in the classic console. dotop sends them as they appear and uses the places again, so a module can bring more. One that does not fit is left out until there is room. Two cells of `tile` take the place of one icon, and they go before the icons. In other windows, dotop shows its own icon or none.

Icons: U+E900 processor, U+E901 screen, U+E902 memory, U+E903 gear, U+E904 disk, U+E905 waves, U+E906 star, U+E907 network of nodes, U+E908 battery, U+E909 part of a circle, U+E90A clock, U+E90B globe, U+E90C folder, U+E90D terminal, U+E90E code, U+E90F music, U+E910 game pad, U+E911 conversation, U+E912 branch, U+E913 shield, U+E914 magnifier, U+E915 window, U+E916 camera, U+E917 play, U+E918 sheet, U+E919 bars, U+E91A pulse, U+E91B table, U+E91C slides, U+E91D letter, U+E91E cloud, U+E91F cylinders, U+E920 printer, U+E921 speaker, U+E922 layers.

If the module does not say `keep`, it must print something at least every 5 seconds or its values are shown as `--`. Unknown words are ignored, so a new module still works with an older dotop. A known word with a wrong format stops the module.

Characters that could control the terminal or take two cells are replaced with `?`.

With any `card`, `chart` or `fact`, the module has a detailed view like the one of the CPU: it opens with a click on its box or its graph, or with its number.

## What it can and cannot change
A module adds to the program or improves what is there, and everything goes back when it is turned off. It cannot remove what the program or another module shows. The division of `large` covers only the oldest corner of a graph, never its latest values. When two modules want the same place, the first one in the list has it, except the facts of a graph, which are shown together.

If something does not exist on a PC, the module should print nothing about it, as the program does with the GPU panel when there is no graphics card.

## What a module should not do
- Change anything its description does not say.
- Install fonts, or write over files that other programs may have open.
- Leave things behind: whatever it installs must go away when it is turned off. Use `undo`.
- Ask for administrator rights or use the network without saying so in its description.

## How it is published
Modules in the list come from the [modules repository](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules) and are signed by its owner. To propose one, open an issue there. Its card is `catalog/v2/ID.txt`, with two lines:

```
TASKMON-CATALOG/2 ID VERSION SHA256 name-en|name-es|about-en|about-es
SIGNATURE
```

The signature is ECDSA P-256 over the first line, in hexadecimal. A new module appears in the list of every dotop from 0.8.0 on, without updating it.
