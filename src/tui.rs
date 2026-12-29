//! Terminal panel: state, animation and drawing. Never touches Windows; it only produces ANSI text.
use crate::model::{GpuSample, Snapshot};
use crate::module_api::{Cells, Chart, Datum, Glyph, Dots, Graph, Highlight, Icon, Listing, Mark, Request, Status, Tile, View, GROUP};
use crate::settings::{Colors, Drawing, Item, Lang, Settings, Units, GRAPH_TIMES, ITEMS};
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write;
use std::time::{Duration, Instant};

type Rgb = (u8, u8, u8);
#[derive(Clone, Copy)]
pub struct Theme {
    bg: Rgb, panel: Rgb, line: Rgb, text: Rgb, muted: Rgb, accent: Rgb, selected: Rgb, fresh: Rgb,
    cpu: [Rgb; 3], gpu: [Rgb; 3], ram: [Rgb; 3],
}
static NIGHT: Theme = Theme {
    bg: (13, 18, 28), panel: (19, 27, 41), line: (48, 66, 92), text: (226, 234, 246), muted: (134, 152, 178), accent: (110, 190, 255), selected: (36, 62, 98), fresh: (110, 240, 160),
    cpu: [(52, 211, 153), (250, 204, 21), (248, 88, 88)], gpu: [(222, 110, 44), (255, 176, 58), (255, 236, 150)], ram: [(56, 139, 253), (139, 120, 250), (236, 100, 200)],
};
/// One color, like an old monitor. The load is told by brightness.
static AMBER: Theme = Theme {
    bg: (18, 11, 2), panel: (30, 19, 4), line: (96, 62, 14), text: (255, 196, 92), muted: (190, 130, 46), accent: (255, 226, 160), selected: (92, 56, 8), fresh: (255, 244, 214),
    cpu: [(176, 104, 14), (255, 170, 40), (255, 232, 170)], gpu: [(176, 104, 14), (255, 170, 40), (255, 232, 170)], ram: [(176, 104, 14), (255, 170, 40), (255, 232, 170)],
};
static LIGHT: Theme = Theme {
    bg: (250, 251, 253), panel: (235, 239, 246), line: (172, 184, 204), text: (22, 30, 46), muted: (84, 98, 122), accent: (16, 84, 190), selected: (190, 214, 250), fresh: (0, 122, 62),
    cpu: [(14, 146, 96), (206, 142, 0), (206, 38, 38)], gpu: [(204, 92, 20), (186, 70, 10), (146, 44, 6)], ram: [(30, 104, 220), (104, 78, 214), (190, 48, 150)],
};
static CONTRAST: Theme = Theme {
    bg: (0, 0, 0), panel: (0, 0, 0), line: (150, 150, 150), text: (255, 255, 255), muted: (214, 214, 214), accent: (255, 255, 0), selected: (0, 60, 160), fresh: (0, 255, 120),
    cpu: [(0, 230, 120), (255, 225, 0), (255, 80, 80)], gpu: [(255, 140, 40), (255, 190, 60), (255, 240, 160)], ram: [(80, 170, 255), (170, 150, 255), (255, 130, 220)],
};
/// Task Manager-inspired palette; the hue identifies the resource even at high load.
static WINDOWS: Theme = Theme {
    bg: (22, 23, 26), panel: (32, 34, 39), line: (64, 69, 82), text: (237, 239, 244), muted: (162, 170, 185), accent: (125, 211, 252), selected: (38, 64, 88), fresh: (110, 231, 183),
    cpu: [(40, 143, 194), (83, 194, 238), (157, 227, 255)],
    gpu: [(111, 70, 181), (157, 112, 225), (194, 151, 248)],
    ram: [(36, 74, 164), (53, 101, 204), (74, 126, 222)],
};
fn theme(colors: Colors) -> Theme {
    match colors { Colors::Night => NIGHT, Colors::Amber => AMBER, Colors::Light => LIGHT, Colors::Contrast => CONTRAST, Colors::Windows => WINDOWS }
}
const THEMES: [Colors; 5] = [Colors::Night, Colors::Amber, Colors::Light, Colors::Contrast, Colors::Windows];
impl From<&crate::module_api::Colors> for Theme {
    fn from(t: &crate::module_api::Colors) -> Self {
        let [bg, panel, line, text, muted, accent, selected, fresh, c0, c1, c2, g0, g1, g2, r0, r1, r2] = t.colors;
        Self { bg, panel, line, text, muted, accent, selected, fresh, cpu: [c0, c1, c2], gpu: [g0, g1, g2], ram: [r0, r1, r2] }
    }
}

/// Graphs run slightly behind, so they always interpolate between two real samples.
const GRAPH_DELAY: f64 = 0.32;
/// How often overall CPU and RAM are read for the graphs.
pub const GRAPH_PERIOD: Duration = Duration::from_millis(250);
/// Seconds per column of dots; each cell has two. Changed with + and -.
const ZOOM: [f64; GRAPH_TIMES] = [0.0625, 0.125, 0.25, 0.5];
const HISTORY: usize = 4096;
/// The same for each processor in the CPU view: the longest time that fits in a wide cell.
const CPU_HISTORY: usize = 600;
const SCROLL_HOLD: Duration = Duration::from_millis(1500);
/// Bits of a braille cell: each side, from the bottom up.
const DOTS: [[u32; 4]; 2] = [[0x40, 0x04, 0x02, 0x01], [0x80, 0x20, 0x10, 0x08]];
const PROGRAM: &str = "dotop";
/// Narrowest window with a note after the name.
const NOTE: usize = 70;
const SEARCH_MAX: usize = 24;
/// Width of the small graph of a module when it only has one line.
const SPARK: usize = 8;
/// Levels kept for it: two per cell, enough for a box as wide as the window.
const LEVELS: usize = 400;
/// Narrowest large graph of a module, and how far behind it runs: they are usually read once per second.
const MODULE_GRAPH: usize = 20;
const MODULE_DELAY: f64 = 1.5;
/// Narrowest box of a module.
const BOX: usize = 30;
/// How long the question before removing a module waits for an answer.
const ASKING: Duration = Duration::from_secs(5);
/// Large values change four times per second: with every frame they could not be read.
const LARGE_PERIOD: Duration = Duration::from_millis(250);
const FRESH_SECS: f64 = 3.0;
const SETTINGS_WIDTH: usize = 46;
pub const MIN_WIDTH: usize = 56;
pub const MIN_HEIGHT: usize = 12;

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}
fn ramp(r: &[Rgb; 3], t: f64) -> Rgb {
    if t < 0.5 { mix(r[0], r[1], t * 2.0) } else { mix(r[1], r[2], t * 2.0 - 1.0) }
}

#[derive(Clone, Copy, PartialEq)]
struct Cell { ch: char, fg: Rgb, bg: Rgb }

/// Grid of cells. Only those that change between frames are sent to the terminal.
/// Rows sent in one frame. The console joins all the changes of a frame in one rectangle and
/// repaints everything inside, so sending graphs and list apart avoids repainting the whole window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part { All, Above(usize), Below(usize) }

pub struct Canvas { pub width: usize, pub height: usize, theme: Theme, /* ends and separator of the labels, if a module gives them */ label: Option<[char; 3]>, /* top left, top right, bottom left, bottom right */ corners: Option<[char; 4]>, own_dots: bool, memory: bool, /* what the window has to receive before the next cells */ before: String, cells: Vec<Cell>, sent: Vec<Cell> }
impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        let blank = Cell { ch: ' ', fg: NIGHT.text, bg: NIGHT.bg };
        Self { width, height, theme: NIGHT, label: None, corners: None, own_dots: false, memory: false, before: String::new(), cells: vec![blank; width * height], sent: Vec::new() }
    }
    fn clear(&mut self) { self.cells.fill(Cell { ch: ' ', fg: self.theme.text, bg: self.theme.bg }); }
    fn near(c: Rgb) -> Rgb { (c.0 / 6 * 6 + 1, c.1 / 6 * 6 + 1, c.2 / 6 * 6 + 1) }
    fn put(&mut self, x: usize, y: usize, ch: char, fg: Rgb, bg: Rgb) {
        // Invisible color changes are not worth sending the cell again.
        let (fg, bg) = (Self::near(fg), Self::near(bg));
        if x < self.width && y < self.height { self.cells[y * self.width + x] = Cell { ch, fg, bg }; }
    }
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, bg: Rgb) {
        for j in y..y + h { for i in x..x + w { self.put(i, j, ' ', self.theme.text, bg); } }
    }
    /// Light around what is drawn in some rows, in its own colors. A window has no transparency, so it goes in the background
    /// of each cell, and the empty ones have two halves, which makes the steps half as high.
    fn glow(&mut self, top: usize, rows: usize) {
        const REACH: (usize, usize) = (9, 9);
        // How much light arrives from the center of a cell to a half of another one, by columns and halves.
        let light: Vec<f32> = (0..REACH.1).flat_map(|t| (0..=REACH.0).map(move |x| (-((x * x) as f32 + (t as f32 + 0.5).powi(2)) / 13.0).exp())).collect();
        let lit: Vec<(usize, usize, Rgb)> = (top..(top + rows).min(self.height)).flat_map(|y| (0..self.width).map(move |x| (x, y)))
            .filter_map(|(x, y)| { let cell = self.cells[y * self.width + x]; (cell.ch != ' ').then_some((x, y, cell.fg)) }).collect();
        let at = |x: usize, half: usize| {
            let mut sum = [0.0f32; 4];
            for (i, j, color) in &lit {
                // Between the center of a cell, 2 * j + 1, and that of a half, half + 0.5.
                let (dx, dy) = (x.abs_diff(*i), if half > 2 * j { half - 2 * j - 1 } else { 2 * j - half });
                if dx > REACH.0 || dy >= REACH.1 { continue; }
                let k = light[dy * (REACH.0 + 1) + dx];
                for (to, from) in sum.iter_mut().zip([color.0, color.1, color.2, 1]) { *to += f32::from(from) * k; }
            }
            let color = [0, 1, 2].map(|i| (sum[i] / sum[3].max(0.01)) as u8);
            mix(self.theme.bg, (color[0], color[1], color[2]), 0.24 * f64::from(sum[3] / (sum[3] + 6.0)))
        };
        // All their steps, and not those of `put`: here they would be seen as bands.
        let (from, to) = (top.saturating_sub(REACH.1 / 2), (top + rows + REACH.1 / 2).min(self.height));
        let colors: Vec<(Rgb, Rgb)> = (from..to).flat_map(|y| (0..self.width).map(move |x| (x, y))).map(|(x, y)| (at(x, 2 * y), at(x, 2 * y + 1))).collect();
        for (cell, (up, down)) in self.cells[from * self.width..to * self.width].iter_mut().zip(colors) {
            if cell.ch != ' ' { cell.bg = mix(up, down, 0.5); } else if up == down { cell.bg = down; } else { *cell = Cell { ch: '\u{2580}', fg: up, bg: down }; }
        }
    }
    fn bg(&self, x: usize, y: usize) -> Rgb { if x < self.width && y < self.height { self.cells[y * self.width + x].bg } else { self.theme.bg } }
    /// Title with a space at each side. With labels, the ends go in those two, so both take the same.
    fn tag(&mut self, x: usize, y: usize, max: usize, s: &str, fg: Rgb) { self.block(x, y, max, s, fg, false); }
    /// The same, in full color.
    fn block(&mut self, x: usize, y: usize, max: usize, s: &str, fg: Rgb, solid: bool) {
        let Some([left, right, _]) = self.label.filter(|_| max > 2) else { return self.text(x, y, max, &format!(" {s} "), fg) };
        let long = s.chars().count().min(max - 2);
        let (first, last) = (self.bg(x, y), self.bg(x + long + 1, y));
        let fill = if solid { fg } else { mix(first, fg, 0.28) };
        self.put(x, y, left, fill, first);
        self.fill(x + 1, y, long, 1, fill);
        self.text(x + 1, y, long, s, if solid { self.theme.bg } else { fg });
        self.put(x + long + 1, y, right, fill, last);
    }
    /// A name in full color joined to a softer one. The separator takes `gap` columns.
    fn pair(&mut self, x: usize, y: usize, (a, b): (&str, &str), gap: usize, fg: Rgb) {
        let Some([_, _, join]) = self.label else { return };
        let (at, long) = (x + 1 + a.chars().count(), b.chars().count());
        let soft = mix(self.bg(x, y), fg, 0.28);
        let last = self.bg(at + gap + long, y);
        self.block(x, y, a.chars().count() + 2, a, fg, true);
        self.put(at, y, join, fg, soft);
        self.fill(at + 1, y, gap - 1 + long, 1, soft);
        self.text(at + gap, y, long, b, self.theme.text);
        if let Some([_, right, _]) = self.label { self.put(at + gap + long, y, right, soft, last); }
    }
    /// A key and what it does. Returns the columns that it takes with the space after it, or None if it does not fit.
    fn key(&mut self, x: usize, y: usize, key: &str, what: &str) -> Option<usize> {
        let (a, b) = (key.chars().count(), what.chars().count());
        let need = a + b + if self.label.is_some() { 4 } else { 3 };
        if x + need > self.width { return None; }
        let th = self.theme;
        if self.label.is_some() { self.pair(x, y, (key, what), 1, th.accent); } else { self.text(x, y, a, key, th.accent); self.text(x + a + 1, y, b, what, th.muted); }
        Some(need)
    }
    /// Writes at most `max` columns and keeps the existing background.
    fn text(&mut self, x: usize, y: usize, max: usize, s: &str, fg: Rgb) {
        for (i, ch) in s.chars().take(max).enumerate() {
            if x + i < self.width && y < self.height {
                let cell = &mut self.cells[y * self.width + x + i];
                cell.fg = fg;
                // Double-width characters would break the row. Icon fonts use the private area, one cell each.
                cell.ch = if ch.is_control() || ch >= '\u{1100}' && !matches!(ch, '\u{2000}'..='\u{26ff}' | '\u{e000}'..='\u{f8ff}' | FIRST_DRAWING..=LAST_DRAWING) { '?' } else { ch };
            }
        }
    }
    fn text_right(&mut self, right: usize, y: usize, max: usize, s: &str, fg: Rgb) {
        let n = s.chars().count().min(max);
        self.text(right.saturating_sub(n), y, n, s, fg);
    }
    /// Changes what the window has in memory for its characters. An icon takes two: its own and the space after it.
    fn from_memory(&mut self, places: &mut Places, drawings: &[(String, String, Dots)], tiles: &[(String, usize, Tile)]) {
        let mut before = std::mem::take(&mut self.before);
        let line = Self::near(self.theme.text);
        // Large values change all the time: while there is one, all the cells of its size keep their place, before any icon.
        let tile = |ch: char| (ch as u32).checked_sub(FIRST_TILE).map(|n| n as usize).filter(|n| *n < tiles.len());
        let set = |t: &(String, usize, Tile)| (t.0.clone(), t.1);
        let shown: Vec<(String, usize)> = self.cells.iter().filter_map(|c| tile(c.ch)).fold(Vec::new(), |mut all, n| { if !all.iter().any(|(id, size)| *id == tiles[n].0 && *size == tiles[n].1) { all.push(set(&tiles[n])); } all });
        let mut codes = vec![None; tiles.len().div_ceil(2)];
        for (i, two) in tiles.chunks(2).enumerate().filter(|(_, two)| two.iter().any(|t| shown.contains(&set(t)))) {
            let dots = std::array::from_fn(|y| u32::from(two[0].2[y]) << 16 | two.get(1).map_or(0, |t| u32::from(t.2[y])));
            codes[i] = char::from_u32(FIRST_TILE + i as u32 * 2).and_then(|key| places.find(key, Some(dots), &mut before));
        }
        for i in 0..self.cells.len() {
            let Cell { ch, fg, .. } = self.cells[i];
            let of = |n: u32| char::from_u32(n).unwrap_or(' ');
            if let Some(n) = tile(ch) { self.cells[i].ch = codes[n / 2].map_or(' ', |code| of(code + n as u32 % 2)); continue; }
            // The line of a trend has its color and shapes that do not fit: all of it stays as it is.
            if let '\u{2800}'..='\u{28ff}' = ch { if fg == line || !self.memory { continue; } if let Some(n) = filled(ch as u32 - 0x2800) { self.cells[i].ch = of(MEMORY + n); } }
            else if (FIRST_DRAWING..=LAST_DRAWING).contains(&ch) || self.memory && ICONS.contains(&ch) {
                let dots = drawings.get((ch as usize).wrapping_sub(FIRST_DRAWING as usize)).map(|d| d.2);
                let Some(n) = places.find(ch, dots, &mut before) else { self.cells[i].ch = ' '; continue };
                self.cells[i].ch = of(n);
                if (i + 1) % self.width != 0 && self.cells[i + 1].ch == ' ' { (self.cells[i + 1].ch, self.cells[i + 1].fg) = (of(n + 1), fg); }
            }
        }
        self.before = before;
    }
    #[allow(dead_code)] // for the demos, which always send everything
    pub fn flush(&mut self, out: &mut String) { self.flush_part(out, Part::All); }
    /// Writes only the changes above or below a row. The rest waits for a later call.
    pub fn flush_part(&mut self, out: &mut String, part: Part) {
        out.clear();
        out.push_str(&self.before);
        self.before.clear();
        let mut started = false;
        let full = self.sent.len() != self.cells.len();
        let (mut colors, mut cursor) = (None, None);
        let split = |y: usize| (y * self.width).min(self.cells.len());
        let range = match part {
            Part::Above(y) if !full => 0..split(y),
            Part::Below(y) if !full => split(y)..self.cells.len(),
            _ => 0..self.cells.len(),
        };
        for (i, cell) in self.cells.iter().enumerate().take(range.end).skip(range.start) {
            if !full {
                let old=self.sent[i];
                // Foreground on a blank cell is invisible; do not send a redundant repaint.
                if old.ch==cell.ch&&old.bg==cell.bg&&(cell.ch==' '||old.fg==cell.fg){continue}
            }
            let (x,y)=(i%self.width,i/self.width);
            if !started{out.push_str("\x1b[?2026h");started=true;}
            if cursor!=Some((x,y)){
                #[cfg(windows)]
                if let Some((cx,cy))=cursor.filter(|(cx,cy)|*cy==y&&*cx<x&&*cx<self.width){
                    let _=cy;let _=write!(out,"\x1b[{}C",x-cx);
                }else{let _=write!(out,"\x1b[{};{}H",y+1,x+1);}
                #[cfg(not(windows))]
                {let _=write!(out,"\x1b[{};{}H",y+1,x+1);}
            }
            let (f,b)=(if cell.ch==' ' {colors.map_or(cell.fg,|(f,_)|f)}else{cell.fg},cell.bg);
            if colors!=Some((f,b)){
                // Native terminals accept separate SGR attributes. The web canvas
                // retains the combined sequence expected by its tiny ANSI reader.
                #[cfg(windows)]
                match colors{
                    Some((of,ob)) if of==f&&ob!=b=>{let _=write!(out,"\x1b[48;2;{};{};{}m",b.0,b.1,b.2);}
                    Some((of,ob)) if ob==b&&of!=f=>{let _=write!(out,"\x1b[38;2;{};{};{}m",f.0,f.1,f.2);}
                    _=>{let _=write!(out,"\x1b[38;2;{};{};{};48;2;{};{};{}m",f.0,f.1,f.2,b.0,b.1,b.2);}
                }
                #[cfg(not(windows))]
                {let _=write!(out,"\x1b[38;2;{};{};{};48;2;{};{};{}m",f.0,f.1,f.2,b.0,b.1,b.2);}
                colors=Some((f,b));
            }
            out.push(match cell.ch { ch @ '\u{2800}'..='\u{28ff}' if self.own_dots => char::from_u32(ch as u32 + OWN_DOTS).unwrap_or(ch), ch => ch });
            cursor = Some((x + 1, y));
        }
        if started { out.push_str("\x1b[?2026l"); }
        if full { self.sent.clone_from(&self.cells); } else { self.sent[range.clone()].copy_from_slice(&self.cells[range]); }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input { Up, Down, PageUp, PageDown, Home, End, Left, Right, Enter, Delete, Backspace, Char(char), Wheel(i32), Click(usize, usize), Escape, Quit }

/// Fine: braille, 2x4 dots per cell. Blocks: 1x2 pixels with blended color. Ascii: plain characters.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Style { Fine, Blocks, Ascii }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort { Name, Pid, Cpu, Gpu, Ram, Module }

struct Row {
    pid: u32, name: String, cpu: Option<f64>, gpu: f64, ram: Option<u64>, readable: bool,
    shown_cpu: f64, shown_gpu: f64, shown_ram: f64, born: Option<Instant>, icon: Option<char>,
}

/// What the window can draw besides ordinary text.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[allow(dead_code)] // the website and the demo only use the first one
pub enum Look {
    #[default] Plain,
    /// Labels and round corners, which Windows Terminal draws by itself with any font.
    Shapes,
    /// Our font: also icons.
    Own,
    /// Our drawings in the memory of the window, which has room for a few: icons, and the dots of a filled graph.
    Memory,
    /// Icons too, with our font as the second one: its dots are asked for by other codes, as the first font has its own.
    Symbols,
}
/// First character that a window keeps in memory, and where the icons start after the 24 ways of filling a cell from below.
/// The order is the one of fonts/terminal.txt.
const MEMORY: u32 = 0xef20;
const MEMORY_ICONS: u32 = MEMORY + 24;
/// Sent once to a window that keeps our drawings: nothing is installed, and they go with it.
#[cfg(any(windows, test))]
pub const DRAWINGS: &str = include_str!("../fonts/terminal.txt");
/// The logo for the windows with our font or our drawings: which character goes in each cell, from `0`. The dots are in true
/// circles, with the golden ratio (tools/make-font.py). Upside down it is the same.
const FINE_LOGO: &str = include_str!("../fonts/logo.txt");
/// Its characters in the font of the classic console. In the memory of Windows Terminal, they take the places of the icons.
const LOGO_FONT: u32 = 0xea00;
#[cfg(any(windows, test))]
const LOGO_DRAWINGS: &str = include_str!("../fonts/logo-terminal.txt");
/// The drawings of the modules, in the cells of a frame. The window never sees these codes.
const FIRST_DRAWING: char = '\u{f0000}';
const LAST_DRAWING: char = '\u{f0fff}';
/// The same for the cells of their large values. Two of them take the place of one icon.
const FIRST_TILE: u32 = 0xf1000;
/// Controls of the settings, for the windows that keep drawings (tools/make-controls.py). Each one has two of those cells,
/// or three, before the ones of the modules.
const CONTROLS: &str = include_str!("../fonts/controls.txt");
#[derive(Clone, Copy)]
enum Control { On, Off, Download, Trash, Arrows }
fn controls() -> Vec<(String, usize, Tile)> {
    CONTROLS.lines().enumerate().map(|(i, hex)| (String::new(), if i < 6 { 0 } else { i / 2 }, std::array::from_fn(|y| hex.get(y * 4..y * 4 + 4).and_then(|row| u16::from_str_radix(row, 16).ok()).unwrap_or(0)))).collect()
}
/// The window has 96 places, and an icon takes two. They are shared by what is on the screen: a drawing that is not there
/// gives its place to another one. With `Look::Memory` the first 24 and the last ones are for the graphs, and our icons
/// start in the others. In the rest, our icons are in the font and all the places are for the modules.
struct Places { first: u32, all: Vec<Place>, frame: u64 }
#[derive(Clone)]
struct Place { icon: char, dots: Option<Dots>, used: u64 }
impl Places {
    fn new(look: Look) -> Self {
        let place = |icon| Place { icon, dots: None, used: 0 };
        if look == Look::Memory { Self { first: MEMORY_ICONS, all: ICONS.map(place).collect(), frame: 4 } } else { Self { first: MEMORY, all: vec![place(' '); 48], frame: 4 } }
    }
    /// Code of the first half of an icon, which is sent to the window if it is not there. None if there is no place.
    fn find(&mut self, icon: char, dots: Option<Dots>, before: &mut String) -> Option<u32> {
        let code = |i: usize| self.first + i as u32 * 2;
        if let Some(i) = self.all.iter().position(|p| p.icon == icon) {
            let new = self.all[i].dots != dots;
            self.all[i] = Place { icon, dots, used: self.frame };
            if new { send(before, code(i) - MEMORY, icon, dots); }
            return Some(code(i));
        }
        // Not one of the last frames, as each may have sent only a part of the window.
        let i = (0..self.all.len()).min_by_key(|i| self.all[*i].used).filter(|i| self.all[*i].used + 3 < self.frame)?;
        self.all[i] = Place { icon, dots, used: self.frame };
        send(before, code(i) - MEMORY, icon, dots);
        Some(code(i))
    }
}
/// One icon for two places, in the format of tools/make-font.py. The others stay.
fn send(out: &mut String, place: u32, icon: char, dots: Option<Dots>) {
    let _ = write!(out, "\x1bP1;{place};1;16;1;2;32;1{{ @");
    if let Some(dots) = dots {
        for half in [16, 0] {
            for line in 0..6 {
                for x in (0..16).rev() { out.push(char::from(63 + (0..6).filter(|k| dots.get(line * 6 + k).is_some_and(|row| row >> (half + x) & 1 == 1)).fold(0u8, |all, k| all | 1 << k))); }
                if line < 5 { out.push('/'); }
            }
            if half == 16 { out.push(';'); }
        }
    } else {
        #[cfg(any(windows, test))]
        {
            let cells = DRAWINGS.split_once("{ @").map_or("", |d| d.1).trim_end_matches("\x1b\\");
            let from = 24 + (icon as usize - *ICONS.start() as usize) * 2;
            for (i, cell) in cells.split(';').skip(from).take(2).enumerate() { if i > 0 { out.push(';'); } out.push_str(cell); }
        }
        #[cfg(not(any(windows, test)))]
        let _ = icon;
    }
    out.push_str("\x1b\\");
}
const ICONS: std::ops::RangeInclusive<char> = '\u{e900}'..='\u{e922}';
/// The upper half of a cell, after the icons: with it, the large numbers can be made of whole dots.
const UPPER: u32 = DOTS[0][2] | DOTS[0][3] | DOTS[1][2] | DOTS[1][3];
/// Which of them is a braille character, if it is one.
const fn filled(bits: u32) -> Option<u32> {
    if bits == UPPER { return Some(MEMORY_ICONS - MEMORY + 70); }
    let (mut left, mut right, mut k) = (0, 0, 0);
    while k < 4 { if bits & DOTS[0][k] != 0 { left = k + 1; } if bits & DOTS[1][k] != 0 { right = k + 1; } k += 1; }
    let (mut all, mut k) = (0, 0);
    while k < 4 { if k < left { all |= DOTS[0][k]; } if k < right { all |= DOTS[1][k]; } k += 1; }
    if all == bits && bits != 0 { Some((left * 5 + right - 1) as u32) } else { None }
}
/// Where our font has its dots, for `Look::Symbols` (tools/make-font.py).
const OWN_DOTS: u32 = 0xec00 - 0x2800;
/// Icons for the parts of the panel and for kinds of programs, never the logo of one. All are in our font, in the order of
/// tools/make-font.py. The names go in lower case and without ".exe".
const PARTS: [(&str, char); 4] = [("cpu", '\u{e900}'), ("gpu", '\u{e901}'), ("ram", '\u{e902}'), ("process", '\u{e903}')];
const PROGRAMS: [(char, &str); 25] = [
    ('\u{e90b}', "chrome firefox msedge msedgewebview2 opera brave vivaldi"), // globe
    ('\u{e90c}', "explorer"), // folder
    ('\u{e90d}', "cmd conhost openconsole windowsterminal wezterm-gui alacritty wsl wslhost powershell pwsh"), // terminal
    ('\u{e90e}', "code devenv python pythonw node cargo rustc rust-analyzer java javaw"), // code
    ('\u{e912}', "git git-remote-https"), // branch
    ('\u{e90f}', "spotify"), // music
    ('\u{e910}', "steam steamwebhelper"), // game
    ('\u{e911}', "slack telegram whatsapp ms-teams teams discord"), // talk
    ('\u{e903}', "svchost services runtimebroker dllhost taskhostw"), // gear
    ('\u{e922}', "system registry smss csrss wininit winlogon lsass"), // layers
    ('\u{e921}', "audiodg"), // speaker
    ('\u{e913}', "msmpeng mpdefendercoreservice nissrv securityhealthservice securityhealthsystray"), // shield
    ('\u{e914}', "searchhost searchindexer searchapp everything"), // magnifier
    ('\u{e915}', "dwm sihost shellexperiencehost startmenuexperiencehost applicationframehost"), // window
    ('\u{e916}', "obs64 zoom"), // camera
    ('\u{e917}', "vlc mpv"), // play
    ('\u{e918}', "notepad notepad++ winword acrobat acrord32"), // sheet
    ('\u{e919}', "taskmgr perfmon"), // bars
    ('\u{e91a}', "dotop taskmon"), // pulse
    ('\u{e91b}', "excel"), // table
    ('\u{e91c}', "powerpnt"), // slides
    ('\u{e91d}', "outlook olk thunderbird"), // letter
    ('\u{e91e}', "onedrive dropbox googledrivefs"), // cloud
    ('\u{e91f}', "postgres mysqld sqlservr"), // cylinders
    ('\u{e920}', "spoolsv"), // printer
];
/// Ends of the labels and what goes between a key and what it does, and the round corners.
const LABEL: [char; 3] = ['\u{e0b6}', '\u{e0b4}', '\u{e0b0}'];
const CORNERS: [char; 4] = ['╭', '╮', '╰', '╯'];
fn own_icon(key: &str) -> Option<char> {
    if let Some((_, icon)) = PARTS.iter().find(|p| p.0 == key) { return Some(*icon); }
    let name = key.strip_prefix("exe:")?;
    let name = name.strip_suffix(".exe").unwrap_or(name);
    PROGRAMS.iter().find(|p| p.1.split(' ').any(|n| n == name)).map(|p| p.0)
}
/// What happens to the settings when they change.
#[derive(Clone, Copy, PartialEq)]
pub enum Storage { None, Saved, Failed }
/// Rows of the settings drawer. Modules are positions in `App::modules`: the panel knows none by name.
#[derive(Clone, Copy, PartialEq, Debug)]
enum DrawerRow { Setting(Item), Spacer, Header, Module(usize), Update(usize), Option(usize, usize), Action(usize, usize), Note(usize), List }
impl DrawerRow { fn selectable(self) -> bool { !matches!(self, Self::Spacer | Self::Header | Self::Note(_)) } }

#[derive(Clone,Debug)]
pub struct CpuDetailView {
    pub name:String, pub logical:usize, pub physical:Option<usize>,pub sockets:Option<usize>,
    pub base_mhz:Option<u32>,pub current_mhz:Option<u32>,pub uptime_secs:u64,
    pub usages:Vec<Option<f64>>,pub threads:Option<u64>,pub handles:Option<u64>,
    pub l1_kb:Option<u64>,pub l2_kb:Option<u64>,pub l3_kb:Option<u64>,
}
/// Position of each area in the last frame, to translate clicks.
#[derive(Default, Clone, Copy)]
struct Layout { list_y: usize, list_h: usize, pid_x: usize, cpu_x: usize, gpu_x: usize, ram_x: usize, extra_x: usize, list_w: usize, set: Rows, settings_toggle: Option<(usize, usize, usize)>, cpu_graph:Option<(usize,usize,usize,usize)>, /* line with the way back */ back: Option<usize> }
/// Settings rows: `first` is the one at `y`, and each takes `step` lines. Values start at `value_x`.
#[derive(Default, Clone, Copy)]
struct Rows { x: usize, y: usize, value_x: usize, step: usize, first: usize, count: usize }

/// Graphics card. Without one, its panel and column are not drawn.
#[derive(PartialEq)]
enum Gpu { Waiting, Missing, Ready(GpuSample) }

pub struct App {
    /// Those that match the search go first; `matches` says how many.
    rows: Vec<Row>,
    matches: usize,
    /// Text to look for, in lower case. Empty: the whole list.
    query: String,
    /// The search is being typed: letters go to `query` instead of being shortcuts.
    typing: bool,
    cpu: VecDeque<(Instant, f64)>,
    ram: VecDeque<(Instant, f64)>,
    gpu: VecDeque<(Instant, f64)>,
    card: Gpu,
    /// The graphics card is read less often than the rest, so its graph needs a longer delay to interpolate.
    gpu_delay: f64,
    target_cpu: f64, target_gpu: f64, target_ram: f64,
    shown_cpu: f64, shown_gpu: f64, shown_ram: f64, cpu_ceiling: f64, gpu_ceiling: f64,
    memory: Option<(u64, u64)>,
    sequence: u64, sample_ms: f64, partial: usize, truncated: bool, incomplete: bool,
    last_sample: Option<Instant>,
    sort: Sort, descending: bool,
    selected: Option<(u32, String)>,
    top: usize, shown_top: f64,
    last_scroll: Option<Instant>,
    paused: Option<Instant>,
    graph_clock: Option<Instant>,
    pub settings: Settings,
    /// Theme of a module, as "module.theme". While that module is not on, the one in `settings` is used.
    pub theme: String,
    /// Column that a module adds to the list.
    column: Option<(String, Cells)>,
    /// Settings changed since the last call to `take_changes`.
    changes: Vec<Item>,
    pub storage: Storage,
    /// Row chosen in the settings panel, if it is open.
    editing: Option<usize>,
    /// Module that is asked about before removing it, and since when; and the same when the last key or click arrived.
    removing: Option<(String, Instant)>, asked: Option<(String, Instant)>,
    fine: bool,
    pub look: Look,
    /// The window keeps drawings in its memory. Always with `Look::Memory`.
    pub keeps: bool,
    places: Option<Places>,
    drawings: Vec<(String, String, Dots)>,
    /// Cells of the controls and for the large values, by module and in its order, with the smallest size that uses each one.
    tiles: Vec<(String, usize, Tile)>, small: bool,
    epoch: Option<Instant>,
    pub stopped: bool,
    layout: Layout,
    last_tick: Option<Instant>,
    /// None: this panel has no modules, as on the website.
    modules: Option<Vec<View>>,
    /// Last levels of each value of each module, for its small graph.
    levels: HashMap<(String, usize), VecDeque<f64>>,
    /// Same for its large graphs, with the scale of each one.
    graphs: HashMap<(String, usize), (VecDeque<(Instant, f64)>, f64)>,
    /// Real speed of the processor.
    pub cpu_mhz: Option<u64>,
    /// Module whose detailed view is open, and where to click to open each one.
    view: Option<String>,
    view_areas: Vec<(usize, usize, usize, usize, String)>,
    /// Last large value of each graph and when it was read.
    large: HashMap<&'static str, (Instant, String)>,
    listing: Listing,
    requests: Vec<Request>,
    cpu_detail_enabled:bool, cpu_detail_open:bool, cpu_detail:Option<CpuDetailView>, cpu_histories:Vec<VecDeque<(Instant,f64)>>, cpu_page:usize,
}
impl App {
    /// `fine`: the terminal can draw braille.
    pub fn new(settings: Settings, fine: bool) -> Self {
        Self { rows: Vec::new(), matches: 0, query: String::new(), typing: false, cpu: VecDeque::new(), ram: VecDeque::new(), gpu: VecDeque::new(), card: Gpu::Waiting, gpu_delay: 0.65,
            target_cpu: 0.0, target_gpu: 0.0, target_ram: 0.0, shown_cpu: 0.0, shown_gpu: 0.0, shown_ram: 0.0, cpu_ceiling: 20.0, gpu_ceiling: 20.0, memory: None, sequence: 0, sample_ms: 0.0, partial: 0, truncated: false, incomplete: false,
            last_sample: None, sort: Sort::Cpu, descending: true, selected: None, top: 0, shown_top: 0.0,
            last_scroll: None, paused: None, graph_clock: None,
            settings, theme: String::new(), column: None, changes: Vec::new(), storage: Storage::None, editing: None, removing: None, asked: None, fine, look: Look::Plain, keeps: false, places: None, drawings: Vec::new(), tiles: controls(), small: false, epoch: None, stopped: false, layout: Layout::default(), last_tick: None, modules: None, levels: HashMap::new(), graphs: HashMap::new(), cpu_mhz: None, view: None, view_areas: Vec::new(), large: HashMap::new(), listing: Listing::Idle, requests: Vec::new(), cpu_detail_enabled:false,cpu_detail_open:false,cpu_detail:None,cpu_histories:Vec::new(),cpu_page:0 }
    }

    pub fn ingest(&mut self, s: Snapshot, now: Instant) {
        if self.paused.is_some() { return; }
        let first = self.last_sample.is_none();
        let mut old: HashMap<(u32, String), (usize, f64, f64, f64, Option<Instant>)> = std::mem::take(&mut self.rows)
            .into_iter().enumerate().map(|(i, r)| ((r.pid, r.name), (i, r.shown_cpu, r.shown_gpu, r.shown_ram, r.born))).collect();
        self.partial = s.rows.iter().filter(|r| r.ram.is_none() || !r.cpu_readable).count();
        let mut rows: Vec<(usize, Row)> = s.rows.into_iter().filter(|r| r.pid != 0).map(|r| {
            let (place, shown_cpu, shown_gpu, shown_ram, born) = old.remove(&(r.pid, r.name.clone()))
                .unwrap_or((usize::MAX, 0.0, 0.0, 0.0, if first { None } else { Some(now) }));
            let gpu = gpu_of(&self.card, r.pid);
            let icon = self.process_icon(&r.name);
            (place, Row { icon, pid: r.pid, name: r.name, cpu: r.cpu, gpu, ram: r.ram, readable: r.cpu_readable, shown_cpu, shown_gpu, shown_ram, born })
        }).collect();
        // While the list is scrolling, each process keeps its place.
        let hold = self.last_scroll.is_some_and(|t| now.saturating_duration_since(t) < SCROLL_HOLD);
        if hold { rows.sort_by_key(|(place, _)| *place); }
        self.rows = rows.into_iter().map(|(_, r)| r).collect();
        if hold { self.put_matches_first(); } else { self.sort_rows(); }
        if let Some(v) = s.cpu { self.target_cpu = v; }
        if let Some(v) = percent(s.memory) { self.target_ram = v; }
        self.memory = s.memory;
        (self.sequence, self.sample_ms, self.truncated, self.incomplete) = (s.sequence, s.sample_ms, s.truncated, !s.enumeration_ok);
        self.last_sample = Some(now);
    }

    /// Quick overall reading: only feeds the graphs.
    pub fn sample(&mut self, cpu: Option<f64>, memory: Option<(u64, u64)>, now: Instant) {
        if self.paused.is_some() { return; }
        if let Some(v) = cpu { push(&mut self.cpu, now, v); }
        if let Some(v) = percent(memory) { push(&mut self.ram, now, v); }
    }

    /// Graphics card reading. None: this computer has no counters for it.
    pub fn ingest_gpu(&mut self, sample: Option<GpuSample>, now: Instant) {
        if self.paused.is_some() || !self.settings.gpu { return; }
        let Some(sample) = sample else {
            self.card = Gpu::Missing;
            if self.sort == Sort::Gpu { self.set_sort(Sort::Cpu); }
            return;
        };
        if let Some(v) = sample.total {
            self.target_gpu = v;
            if let Some((last, _)) = self.gpu.back() {
                let gap = now.saturating_duration_since(*last).as_secs_f64();
                if gap < 3.0 { self.gpu_delay = self.gpu_delay.max(gap + 0.15); }
            }
            push(&mut self.gpu, now, v);
        }
        self.card = Gpu::Ready(sample);
        for r in &mut self.rows { r.gpu = gpu_of(&self.card, r.pid); }
    }

    fn style(&self) -> Style {
        match self.settings.drawing {
            Drawing::Ascii => Style::Ascii,
            Drawing::Braille => Style::Fine,
            Drawing::Auto if self.fine => Style::Fine,
            Drawing::Auto | Drawing::Blocks => Style::Blocks,
        }
    }
    fn has_gpu(&self) -> bool { self.settings.gpu && self.card != Gpu::Missing }
    pub fn take_changes(&mut self) -> Vec<Item> { std::mem::take(&mut self.changes) }
    pub fn set_modules(&mut self, modules: Vec<View>, now: Instant) {
        let chosen = self.editing.and_then(|i| self.drawer_rows().get(i).copied()).map(|row| (row, self.row_name(row)));
        for m in &modules {
            // Other modules may be the ones with news.
            if self.modules().iter().any(|old| old.card.id == m.card.id && old.output.readings == m.output.readings) { continue; }
            for (i, d) in m.output.data.iter().enumerate() {
                let Some(level) = d.as_ref().and_then(|d| d.level) else { continue };
                let history = self.levels.entry((m.card.id.clone(), i)).or_default();
                history.push_back(level);
                if history.len() > LEVELS { history.pop_front(); }
            }
            for (i, g) in m.output.graphs.iter().enumerate() {
                let Some(g) = g else { continue };
                push(&mut self.graphs.entry((m.card.id.clone(), i)).or_insert((VecDeque::new(), 20.0)).0, now, g.level);
            }
        }
        self.levels.retain(|(id, i), _| modules.iter().any(|m| m.card.id == *id && m.status == Status::On && m.output.data.get(*i).is_some_and(Option::is_some)));
        self.graphs.retain(|(id, i), _| modules.iter().any(|m| m.card.id == *id && m.status == Status::On && m.output.graphs.get(*i).is_some_and(Option::is_some)));
        // A drawing keeps its number while the panel is open, so that nothing on the screen changes.
        for m in modules.iter().filter(|m| m.status == Status::On) {
            for (name, dots) in &m.output.drawings {
                match self.drawings.iter_mut().find(|d| d.0 == m.card.id && d.1 == *name) {
                    Some(d) => d.2 = *dots,
                    None => if self.drawings.len() <= LAST_DRAWING as usize - FIRST_DRAWING as usize { self.drawings.push((m.card.id.clone(), name.clone(), *dots)); }
                }
            }
        }
        for m in modules.iter().filter(|m| m.status == Status::On) {
            for (i, (_, dots)) in m.output.tiles.iter().enumerate() {
                let size = m.output.figures.iter().position(|set| set.values().flatten().flatten().any(|n| *n == Some(i))).unwrap_or(usize::MAX);
                match self.tiles.iter_mut().filter(|t| t.0 == m.card.id).nth(i) {
                    Some(t) => (t.1, t.2) = (size, *dots),
                    None => self.tiles.push((m.card.id.clone(), size, *dots)),
                }
            }
        }
        self.modules = Some(modules);
        for i in 0..self.rows.len() { self.rows[i].icon = self.process_icon(&self.rows[i].name); }
        let column = self.working().find_map(|m| m.output.column.clone());
        self.column = column;
        if self.column.is_none() && self.sort == Sort::Module { self.set_sort(Sort::Cpu); }
        // The same row stays chosen even if others appear or go.
        if let Some((row, name)) = chosen {
            let rows = self.drawer_rows();
            let same = |r: &DrawerRow| std::mem::discriminant(r) == std::mem::discriminant(&row) && self.row_name(*r) == name;
            let module = |r: &DrawerRow| matches!(r, DrawerRow::Module(_)) && !name.0.is_empty() && self.row_name(*r).0 == name.0;
            let place = rows.iter().position(same).or_else(|| rows.iter().position(module));
            self.editing = Some(place.unwrap_or(self.editing.unwrap_or(0).min(rows.len() - 1)));
        }
    }
    /// Module and action of a row, or which setting it is.
    fn row_name(&self, row: DrawerRow) -> (String, String) {
        let id = |i: usize| self.modules().get(i).map_or(String::new(), |m| m.card.id.clone());
        match row {
            DrawerRow::Setting(item) => (String::new(), format!("{item:?}")),
            DrawerRow::Module(i) | DrawerRow::Update(i) | DrawerRow::Note(i) => (id(i), String::new()),
            DrawerRow::Option(i, o) => (id(i), self.modules()[i].output.options.get(o).map_or(String::new(), |o| o.key.clone())),
            DrawerRow::Action(i, a) => (id(i), self.modules()[i].output.actions.get(a).map_or(String::new(), |a| a.key.clone())),
            DrawerRow::Spacer | DrawerRow::Header | DrawerRow::List => Default::default(),
        }
    }
    fn modules(&self) -> &[View] { self.modules.as_deref().unwrap_or(&[]) }
    fn working(&self) -> impl Iterator<Item = &View> { self.modules().iter().filter(|m| m.status == Status::On) }
    /// Symbol for a part of the panel, a program (`exe:name`) or a module, which brings its own. Modules can change ours.
    fn icon(&self, key: &str) -> Option<char> {
        if self.style() == Style::Ascii { return None; }
        let ours = matches!(self.look, Look::Own | Look::Symbols | Look::Memory);
        // Of the private area, only what is in our font. The rest would be seen as empty boxes.
        let has = |icon: &char| if ICONS.contains(icon) { ours } else if *icon >= FIRST_DRAWING { self.keeps } else { !matches!(icon, '\u{e000}'..='\u{f8ff}') };
        let of = |m: &View, icon: &Icon| match icon {
            Icon::Char(ch) => Some(*ch),
            Icon::Drawing(name) => self.drawings.iter().position(|d| d.0 == m.card.id && d.1 == *name).and_then(|i| char::from_u32(FIRST_DRAWING as u32 + i as u32)),
        };
        // What the window cannot draw leaves its place to the next one, up to ours.
        self.working().filter_map(|m| m.output.icons.get(key).and_then(|i| of(m, i))).find(has)
            .or_else(|| { let id = key.strip_prefix("module:")?; let m = self.modules().iter().find(|m| m.card.id == id)?; of(m, m.output.symbol.as_ref()?).filter(has) })
            .or_else(|| own_icon(key).filter(has))
    }
    fn process_icon(&self, name: &str) -> Option<char> {
        self.icon(&format!("exe:{}", name.to_lowercase())).or_else(|| self.icon("process"))
    }
    fn with_icon(&self, key: &str, text: &str) -> String { self.icon(key).map_or(text.into(), |icon| format!("{icon} {text}")) }
    /// "module.theme" to its colors, if that module is on.
    fn module_theme(&self, name: &str) -> Option<&crate::module_api::Colors> {
        let (id, key) = name.split_once('.')?;
        self.working().find(|m| m.card.id == id)?.output.themes.iter().find(|t| t.key == key)
    }
    /// The themes of the program, and then those of the modules.
    fn next_theme(&mut self, forward: bool) {
        let extra: Vec<String> = self.working().flat_map(|m| m.output.themes.iter().map(|t| format!("{}.{}", m.card.id, t.key))).collect();
        let count = THEMES.len() + extra.len();
        let now = extra.iter().position(|t| *t == self.theme).map_or_else(|| THEMES.iter().position(|c| *c == self.settings.colors).unwrap_or(0), |i| THEMES.len() + i);
        let next = (now + if forward { 1 } else { count - 1 }) % count;
        if next < THEMES.len() { self.settings.colors = THEMES[next]; self.theme.clear(); } else { self.theme.clone_from(&extra[next - THEMES.len()]); }
    }
    /// Facts for one of the graphs of the program: the speed of the CPU, and those of the modules.
    fn detail(&self, key: &str) -> String {
        let speed = self.speed().filter(|_| key == "cpu");
        speed.into_iter().chain(self.working().filter_map(|m| m.output.details.get(key).cloned())).collect::<Vec<_>>().join(" | ")
    }
    fn speed(&self) -> Option<String> { self.cpu_mhz.map(|mhz| format!("{:.2} GHz", mhz as f64 / 1000.0)) }
    fn own(&self, texts: &[String; 2]) -> String { texts[usize::from(self.settings.lang == Lang::Es)].clone() }
    /// The font of the terminal may change while running.
    pub fn set_fine(&mut self, fine: bool) { self.fine = fine; }
    pub fn set_listing(&mut self, listing: Listing) { self.listing = listing; }
    pub fn take_requests(&mut self) -> Vec<Request> { std::mem::take(&mut self.requests) }
    pub fn enable_cpu_detail(&mut self){self.cpu_detail_enabled=true;}
    pub fn cpu_detail_open(&self)->bool{self.cpu_detail_enabled&&self.cpu_detail_open}
    pub fn is_paused(&self)->bool{self.paused.is_some()}
    fn toggle_pause(&mut self,now:Instant){
        match self.paused.take(){
            Some(since)=>{
                let gap=now.saturating_duration_since(since);
                for (t,_) in self.cpu.iter_mut().chain(self.gpu.iter_mut()).chain(self.ram.iter_mut()){*t+=gap;}
                for (history,_) in self.graphs.values_mut(){for (t,_) in history{*t+=gap;}}
                for history in &mut self.cpu_histories{for (t,_) in history{*t+=gap;}}
            }
            None=>self.paused=Some(now)
        }
    }
    fn toggle_cpu_detail(&mut self){
        if !self.cpu_detail_enabled{return}
        self.cpu_detail_open=!self.cpu_detail_open;self.cpu_detail=None;self.cpu_histories.clear();self.cpu_page=0;
        self.editing=None;self.layout=Layout::default();
    }
    pub fn ingest_cpu_detail(&mut self,detail:CpuDetailView,now:Instant){
        if !self.cpu_detail_open()||self.is_paused(){return}
        self.cpu_histories.resize_with(detail.usages.len().min(256),VecDeque::new);
        for (history,value) in self.cpu_histories.iter_mut().zip(&detail.usages){
            if let Some(v)=value.filter(|v|v.is_finite()){history.push_back((now,v.clamp(0.0,100.0)));}
            while history.len()>CPU_HISTORY {history.pop_front();}
        }
        self.cpu_detail=Some(detail);
    }
    fn drawer_rows(&self) -> Vec<DrawerRow> {
        let mut rows: Vec<_> = ITEMS.iter().copied().map(DrawerRow::Setting).collect();
        if let Some(modules) = &self.modules {
            // What a module lets the user choose is one more setting, next to those of the program.
            for (i, m) in modules.iter().enumerate().filter(|(_, m)| m.status == Status::On) { rows.extend((0..m.output.options.len()).map(|o| DrawerRow::Option(i, o))); }
            rows.extend([DrawerRow::Spacer, DrawerRow::Header]);
            for (i, m) in modules.iter().enumerate() {
                rows.push(DrawerRow::Module(i));
                if m.update.is_some() && matches!(m.status, Status::On | Status::Off) { rows.push(DrawerRow::Update(i)); }
                if m.status == Status::On { rows.extend((0..m.output.actions.len()).map(|a| DrawerRow::Action(i, a))); }
                if !m.output.note.is_empty() { rows.push(DrawerRow::Note(i)); }
            }
            rows.push(DrawerRow::List);
        }
        rows
    }
    fn move_setting(&mut self, forward:bool){
        let rows=self.drawer_rows();
        self.editing=self.editing.map(|i|{
            if forward{((i+1)..rows.len()).find(|&j|rows[j].selectable()).unwrap_or(i)}
            else{(0..i).rev().find(|&j|rows[j].selectable()).unwrap_or(i)}
        });
    }
    fn activate_setting(&mut self, i: usize, forward: bool) {
        let id = |m: usize| self.modules()[m].card.id.clone();
        let request = match self.drawer_rows().get(i).copied() {
            Some(DrawerRow::Setting(item)) => return self.change(item, forward),
            Some(DrawerRow::Module(m)) if !matches!(self.modules()[m].status, Status::Downloading { .. } | Status::Installing) => Request::Toggle(id(m)),
            Some(DrawerRow::Update(m)) => Request::Update(id(m)),
            Some(DrawerRow::Option(m, o)) => {
                let (option, now) = (&self.modules()[m].output.options[o], self.modules()[m].chosen.get(o).copied().unwrap_or(0));
                let count = option.values.len();
                Request::Set(id(m), option.key.clone(), option.values[(now + if forward { 1 } else { count - 1 }) % count].0.clone())
            }
            Some(DrawerRow::Action(m, a)) => Request::Act(id(m), self.modules()[m].output.actions[a].key.clone()),
            Some(DrawerRow::List) if self.listing != Listing::Checking => Request::List,
            _ => return,
        };
        self.requests.push(request);
    }
    fn removable(&self, row: Option<&DrawerRow>) -> bool {
        matches!(row, Some(DrawerRow::Module(m)) if !self.modules()[*m].local && matches!(self.modules()[*m].status, Status::On | Status::Off | Status::Invalid))
    }
    /// The cells of a control, or None if the window cannot keep them.
    fn control(&self, which: Control) -> Option<Vec<char>> {
        if !self.keeps || self.style() == Style::Ascii { return None; }
        let cells: &[u32] = match which { Control::On => &[0, 1, 2], Control::Off => &[4, 5, 3], Control::Download => &[6, 7], Control::Trash => &[8, 9], Control::Arrows => &[10, 11] };
        cells.iter().map(|n| char::from_u32(FIRST_TILE + n)).collect()
    }
    /// Where the row of a module is clicked to remove it, from the start of its value.
    fn trash_area(&self) -> std::ops::Range<usize> { if self.control(Control::Trash).is_some() { 16..20 } else { 15..23 } }
    fn remove_setting(&mut self, i: usize, now: Instant) {
        let rows = self.drawer_rows();
        if !self.removable(rows.get(i)) { return; }
        if let DrawerRow::Module(m) = rows[i] {
            let id = self.modules()[m].card.id.clone();
            // The first time it only asks. Any other key or click is a no, and so is waiting.
            if self.asked.as_ref().is_some_and(|(asked, at)| *asked == id && now.saturating_duration_since(*at) < ASKING) { self.requests.push(Request::Remove(id)); }
            else { self.removing = Some((id, now)); }
        }
    }
    fn changed(&mut self, item: Item) {
        if !self.changes.contains(&item) { self.changes.push(item); }
        if item == Item::Gpu {
            // What was read before hiding it no longer counts.
            self.gpu.clear();
            (self.target_gpu, self.shown_gpu) = (0.0, 0.0);
            if self.card != Gpu::Missing { self.card = Gpu::Waiting; }
            for r in &mut self.rows { r.gpu = 0.0; r.shown_gpu = 0.0; }
            if self.sort == Sort::Gpu { self.set_sort(Sort::Cpu); }
        }
    }
    fn change(&mut self, item: Item, forward: bool) {
        if item == Item::Colors { self.next_theme(forward); } else { self.settings.step(item, forward); }
        self.changed(item);
    }

    fn tr(&self, en: &'static str, es: &'static str) -> &'static str { if self.settings.lang == Lang::En { en } else { es } }

    fn sort_rows(&mut self) {
        let (sort, descending) = (self.sort, self.descending);
        let cells = self.column.as_ref().map(|c| &c.1);
        let number = |pid: u32| cells.and_then(|c| c.get(&pid)).and_then(|c| c.number);
        self.rows.sort_by(|a, b| {
            let by = |x: Option<f64>, y: Option<f64>| match (x, y) {
                (Some(x), Some(y)) => if descending { y.total_cmp(&x) } else { x.total_cmp(&y) },
                // No data: always last.
                (x, y) => y.is_some().cmp(&x.is_some()),
            };
            let plain = |o: Ordering| if descending { o.reverse() } else { o };
            match sort {
                Sort::Name => plain(a.name.to_lowercase().cmp(&b.name.to_lowercase())),
                Sort::Pid => plain(a.pid.cmp(&b.pid)),
                Sort::Cpu => by(a.cpu, b.cpu).then_with(|| b.ram.cmp(&a.ram)),
                Sort::Gpu => plain(a.gpu.total_cmp(&b.gpu)).then_with(|| b.ram.cmp(&a.ram)),
                Sort::Ram => by(a.ram.map(|v| v as f64), b.ram.map(|v| v as f64)),
                Sort::Module => by(number(a.pid), number(b.pid)).then_with(|| b.ram.cmp(&a.ram)),
            }.then_with(|| a.pid.cmp(&b.pid))
        });
        self.put_matches_first();
    }
    /// Keeps the order inside each group.
    fn put_matches_first(&mut self) {
        self.matches = self.rows.len();
        if self.query.is_empty() { return; }
        let query = &self.query;
        let found = |r: &Row| r.name.to_lowercase().contains(query) || r.pid.to_string().starts_with(query);
        self.rows.sort_by_cached_key(|r| !found(r));
        self.matches = self.rows.iter().filter(|r| found(r)).count();
    }
    /// Only the website asks: its keys pass through the browser first.
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
    pub fn is_typing(&self) -> bool { self.typing }
    fn search(&mut self, query: String) {
        self.query = query;
        self.last_scroll = None;
        self.sort_rows();
        // Back to the whole list: the chosen process stays in sight.
        self.top = if self.query.is_empty() { self.selected_index().map_or(0, |i| i.saturating_sub(self.layout.list_h / 2)) } else { 0 };
        self.shown_top = self.top as f64;
    }
    /// Keys while the search is typed. False: the key keeps its usual meaning.
    fn type_search(&mut self, input: Input) -> bool {
        match input {
            Input::Char(ch) => if self.query.chars().count() < SEARCH_MAX && !(ch == ' ' && self.query.is_empty()) {
                let query = self.query.chars().chain(ch.to_lowercase()).collect();
                self.search(query);
            },
            Input::Backspace => { let mut query = self.query.clone(); query.pop(); self.search(query); }
            Input::Enter => self.typing = false,
            Input::Escape => { self.typing = false; self.search(String::new()); }
            Input::Click(..) => { self.typing = false; return false; }
            Input::Left | Input::Right | Input::Delete => {}
            _ => return false,
        }
        true
    }
    fn set_sort(&mut self, sort: Sort) {
        if self.sort == sort { self.descending = !self.descending; }
        else { self.sort = sort; self.descending = matches!(sort, Sort::Cpu | Sort::Gpu | Sort::Ram | Sort::Module); }
        self.last_scroll = None;
        self.top = 0;
        self.sort_rows();
    }
    fn selected_index(&self) -> Option<usize> {
        let (pid, name) = self.selected.as_ref()?;
        self.rows[..self.matches].iter().position(|r| r.pid == *pid && r.name == *name)
    }
    fn select(&mut self, index: usize) {
        if let Some(r) = self.rows[..self.matches].get(index) { self.selected = Some((r.pid, r.name.clone())); }
    }
    fn step(&mut self, delta: isize) {
        if self.matches == 0 { return; }
        let last = self.matches - 1;
        let index = match self.selected_index() {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None => self.top.min(last),
        };
        self.select(index);
        let page = self.layout.list_h.max(1);
        if index < self.top { self.top = index; } else if index >= self.top + page { self.top = index + 1 - page; }
    }

    /// Returns false when it is time to quit.
    pub fn handle(&mut self, input: Input, now: Instant) -> bool {
        self.asked = self.removing.take();
        if self.cpu_detail_open(){
            match input{
                Input::Quit|Input::Char('q'|'Q')=>return false,
                Input::Escape|Input::Char('i'|'I')|Input::Click(0..=17,0)=>self.toggle_cpu_detail(),
                Input::Char('s'|'S')=>{self.toggle_cpu_detail();self.editing=Some(0);},
                Input::Char(' ')=>self.toggle_pause(now),
                Input::Char('+')=>if self.settings.graph_time>1{self.change(Item::GraphTime,false);},
                Input::Char('-')=>if self.settings.graph_time<GRAPH_TIMES{self.change(Item::GraphTime,true);},
                Input::Down|Input::PageDown|Input::Right=>self.cpu_page=self.cpu_page.saturating_add(1),
                Input::Up|Input::PageUp|Input::Left=>self.cpu_page=self.cpu_page.saturating_sub(1),
                Input::Wheel(n)=>self.cpu_page=self.cpu_page.saturating_add_signed(n as isize),
                _=>{}
            }
            return true
        }
        if self.view().is_some() {
            match input {
                Input::Quit | Input::Char('q' | 'Q') => return false,
                Input::Escape => self.view = None,
                Input::Click(0..=10, y) if self.layout.back == Some(y) => self.view = None,
                Input::Char('s' | 'S') => { self.view = None; self.editing = Some(0); }
                Input::Char(' ') => self.toggle_pause(now),
                Input::Char(n @ '1'..='9') => { let open = self.view.take(); self.open_view(n); if self.view == open { self.view = None; } }
                _ => {}
            }
            return true;
        }
        if self.typing && self.type_search(input) { return true; }
        let page = self.layout.list_h.max(1) as isize;
        let choosing = self.editing.is_some() && matches!(input, Input::Up | Input::Down);
        let moves = !choosing && matches!(input, Input::Up | Input::Down | Input::PageUp | Input::PageDown | Input::Home | Input::End | Input::Wheel(_));
        match input {
            Input::Quit | Input::Char('q' | 'Q') => return false,
            Input::Escape => {
                if self.editing.is_some() { self.editing = None; }
                else if !self.query.is_empty() { self.search(String::new()); }
                else { return false; }
            }
            Input::Char('f' | 'F' | '/') => { self.editing = None; self.typing = true; }
            Input::Char('i' | 'I') if self.editing.is_none()=>self.toggle_cpu_detail(),
            Input::Delete | Input::Char('x' | 'X') if self.editing.is_some()=>self.remove_setting(self.editing.unwrap(), now),
            Input::Delete | Input::Backspace => {}
            Input::Char(' ') if self.editing.is_some()=>self.activate_setting(self.editing.unwrap(),true),
            Input::Char('s' | 'S') => self.editing = if self.editing.is_none() { Some(0) } else { None },
            Input::Up if self.editing.is_some() => self.move_setting(false),
            Input::Down if self.editing.is_some() => self.move_setting(true),
            Input::Left | Input::Right | Input::Enter => if let Some(i) = self.editing { self.activate_setting(i, input != Input::Left); },
            Input::Up => self.step(-1),
            Input::Down => self.step(1),
            Input::PageUp => self.step(-page),
            Input::PageDown => self.step(page),
            Input::Home => self.step(isize::MIN / 2),
            Input::End => self.step(isize::MAX / 2),
            Input::Wheel(n) => self.top = self.top.saturating_add_signed(n as isize * 3),
            Input::Char('c' | 'C') => self.set_sort(Sort::Cpu),
            Input::Char('m' | 'M') => self.set_sort(Sort::Ram),
            Input::Char('p' | 'P') => self.set_sort(Sort::Pid),
            Input::Char('n' | 'N') => self.set_sort(Sort::Name),
            Input::Char('g' | 'G') => if self.has_gpu() { self.set_sort(Sort::Gpu) },
            Input::Char('e' | 'E') => if self.column.is_some() { self.set_sort(Sort::Module) },
            Input::Char('v' | 'V') => self.change(Item::Gpu, true),
            Input::Char(n @ '1'..='9') if self.editing.is_none() => self.open_view(n),
            Input::Char('+') => if self.settings.graph_time > 1 { self.change(Item::GraphTime, false); },
            Input::Char('-') => if self.settings.graph_time < GRAPH_TIMES { self.change(Item::GraphTime, true); },
            Input::Char(' ') => self.toggle_pause(now),
            Input::Char(_) => {}
            Input::Click(x, y) => {
                let l = self.layout;
                if l.settings_toggle.is_some_and(|(start, end, row)| y == row && (start..end).contains(&x)) {
                    self.editing = if self.editing.is_none() { Some(0) } else { None };
                    return true;
                }
                let row = y.saturating_sub(l.set.y) / l.set.step.max(1);
                if self.editing.is_some() && x >= l.set.x {
                    if y >= l.set.y && row < l.set.count {
                        let i = l.set.first + row;
                        if self.drawer_rows().get(i).is_some_and(|r|r.selectable()){
                            self.editing=Some(i);
                            if matches!(self.drawer_rows().get(i),Some(DrawerRow::List)) || x>=l.set.value_x {
                                if self.removable(self.drawer_rows().get(i))&&self.trash_area().contains(&(x-l.set.value_x)) {self.remove_setting(i, now);}
                                else{self.activate_setting(i,x>l.set.value_x+1);}
                            }
                        }
                    }
                    return true;
                }
                if self.editing.is_none() {
                    if let Some(area) = self.view_areas.iter().find(|a| (a.0..a.0 + a.2).contains(&x) && (a.1..a.1 + a.3).contains(&y)) { self.view = Some(area.4.clone()); return true; }
                }
                if self.editing.is_none()&&self.cpu_detail_enabled&&l.cpu_graph.is_some_and(|(gx,gy,gw,gh)|(gx..gx+gw).contains(&x)&&(gy..gy+gh).contains(&y)){self.toggle_cpu_detail();return true}
                if l.list_h == 0 || x >= l.list_w { return true; }
                if y + 1 == l.list_y {
                    self.set_sort(if x < l.pid_x { Sort::Name } else if x < l.cpu_x { Sort::Pid } else if x < l.gpu_x { Sort::Cpu } else if x < l.ram_x { Sort::Gpu } else if x < l.extra_x { Sort::Ram } else { Sort::Module });
                } else if (l.list_y..l.list_y + l.list_h).contains(&y) {
                    self.select(self.shown_top.round() as usize + y - l.list_y);
                }
            }
        }
        if moves { self.last_scroll = Some(now); }
        true
    }

    fn tick(&mut self, now: Instant) {
        let dt = self.last_tick.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f64()).min(0.25);
        self.last_tick = Some(now);
        if self.is_paused(){return}
        let ease = |shown: &mut f64, target: f64, speed: f64| {
            *shown += (target - *shown) * (1.0 - (-dt * speed).exp());
        };
        ease(&mut self.shown_cpu, self.target_cpu, 6.0);
        if self.settings.gpu { ease(&mut self.shown_gpu, self.target_gpu, 6.0); }
        ease(&mut self.shown_ram, self.target_ram, 6.0);
        for r in &mut self.rows {
            ease(&mut r.shown_cpu, r.cpu.unwrap_or(0.0), 6.0);
            if self.settings.gpu { ease(&mut r.shown_gpu, r.gpu, 6.0); }
            ease(&mut r.shown_ram, r.ram.unwrap_or(0) as f64, 6.0);
        }
        self.top = self.top.min(self.matches.saturating_sub(self.layout.list_h));
        ease(&mut self.shown_top, self.top as f64, 16.0);
        if (self.shown_top - self.top as f64).abs() < 0.3 { self.shown_top = self.top as f64; }
    }

    /// Part of frame `n` to send at rest: two of graphs for each one of the list.
    pub fn part(&self, n: u64, height: usize) -> Part {
        // The settings drawer and the CPU view cross both areas.
        if self.editing.is_some() || self.cpu_detail_open() || self.view().is_some() || self.is_paused() { return Part::All; }
        let y = under_panels(height);
        if n % 3 == 2 { Part::Below(y) } else { Part::Above(y) }
    }

    pub fn draw(&mut self, c: &mut Canvas, now: Instant) {
        c.memory = self.look == Look::Memory;
        let before = std::mem::take(&mut self.small);
        self.paint(c, now);
        #[cfg(any(windows, test))]
        if c.memory && self.small != before {
            // The logo takes the places of the icons, and leaves them empty.
            if self.small { c.before.push_str(LOGO_DRAWINGS); } else { self.places = Some(Places { first: MEMORY_ICONS, all: vec![Place { icon: ' ', dots: None, used: 0 }; ICONS.count()], frame: 4 }); }
        }
        #[cfg(not(any(windows, test)))]
        let _ = before;
        if self.small { return; }
        if !self.keeps { return; }
        let look = self.look;
        let places = self.places.get_or_insert_with(|| Places::new(look));
        places.frame += 1;
        c.from_memory(places, &self.drawings, &self.tiles);
    }
    /// What this window can draw, once it has been asked. It starts with an empty memory.
    pub fn set_look(&mut self, look: Look, keeps: bool) { (self.look, self.keeps, self.places) = (look, keeps || look == Look::Memory, None); }
    fn paint(&mut self, c: &mut Canvas, now: Instant) {
        self.tick(now);
        if self.removing.as_ref().is_some_and(|(_, at)| now.saturating_duration_since(*at) >= ASKING) { self.removing = None; }
        c.theme = self.module_theme(&self.theme).map_or_else(|| theme(self.settings.colors), Theme::from);
        let drawn = self.style() != Style::Ascii && self.look != Look::Plain;
        c.own_dots = self.look == Look::Symbols;
        // Those of a module win over ours.
        c.label = drawn.then(|| self.working().find_map(|m| m.output.label).unwrap_or(LABEL));
        c.corners = drawn.then(|| self.working().find_map(|m| m.output.corners).unwrap_or(CORNERS));
        let th = c.theme;
        c.clear();
        let (w, h) = (c.width, c.height);
        if w < MIN_WIDTH || h < MIN_HEIGHT {
            self.layout = Layout::default();
            self.draw_card(c);
            return;
        }
        self.view_areas.clear();
        if self.cpu_detail_open(){self.draw_cpu_detail(c,now);return}
        if let Some(m) = self.view().cloned() { self.layout = Layout { back: Some(c.height - 1), ..Layout::default() }; self.draw_view(c, &m); return; }
        self.draw_title(c, now);
        let panel_h = panel_height(h);
        let (top, gap) = (1 + gap(h), gap(h));
        let has_gpu = self.has_gpu();
        let own = if has_gpu { 3 } else { 2 };
        // Reserve the entire right-hand column, not just the process table.
        let settings_w = if self.editing.is_none() { 0 } else if w >= MIN_WIDTH + SETTINGS_WIDTH { SETTINGS_WIDTH } else { w };
        let monitor_w = w - settings_w;
        let graph_w = if monitor_w == 0 { w } else { monitor_w };
        // Graphs of the modules go after the ones of the program, while there is room. The rest become a line in a box.
        let wanted: Vec<((String, usize), Graph)> = self.working().flat_map(|m| m.output.graphs.iter().enumerate().filter_map(|(i, g)| Some(((m.card.id.clone(), i), g.clone()?)))).collect();
        let room = (graph_w - 1) / (MODULE_GRAPH + 1);
        let (extra, rest) = wanted.split_at(wanted.len().min(room.saturating_sub(own)));
        let panels = own + extra.len();
        let width = (graph_w - 1 - panels) / panels;
        // Graphs advance at half the pace of the bars: less traffic, no visible difference.
        if self.graph_clock.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(60)) { self.graph_clock = Some(now); }
        let clock = self.paused.unwrap_or(self.graph_clock.unwrap_or(now));
        let epoch = *self.epoch.get_or_insert(now);
        let dot = ZOOM[self.settings.graph_time - 1];
        let style = self.style();
        let plot = |delay: f64| Plot { style, clock, epoch, dot, delay };
        let seconds = width as f64 * 2.0 * dot;
        // The scale follows the highest visible peak.
        let ceiling = |shown: &mut f64, history: &VecDeque<(Instant, f64)>, delay: f64| {
            let target=((visible_peak(history,clock,delay+seconds)*1.25/5.0).ceil()*5.0).clamp(10.0,100.0);
            // Hysteresis keeps the chart scale stable and avoids repainting the entire graph
            // for an invisible fractional change. Never leave a new peak outside the scale.
            if target>*shown || target<*shown*0.75{*shown=target;}
        };
        ceiling(&mut self.cpu_ceiling, &self.cpu, GRAPH_DELAY);
        if has_gpu { ceiling(&mut self.gpu_ceiling, &self.gpu, self.gpu_delay); }
        for (history, top) in self.graphs.values_mut() { ceiling(top, history, MODULE_DELAY); }
        let of = self.tr("of", "de");
        let gib = |(used, total): (u64, u64)| format!("{:.1} {of} {:.1} GiB", used as f64 / 1073741824.0, total as f64 / 1073741824.0);
        // The last panel takes the columns left over.
        let place = |i: usize| { let x = 1 + i * (width + 1); (x, if i + 1 == panels { graph_w - 1 - x } else { width }) };
        if monitor_w > 0 {
            let (x, pw) = place(0);
            let value = self.held("cpu", format!("{:.1}%", self.shown_cpu), now);
            Panel { x, y: top, w: pw, h: panel_h, title: &self.with_icon("cpu", "CPU"), large: self.large("cpu", &value, (width, panel_h)), value,
                note: format!("0-{:.0}% | {:.0} s", self.cpu_ceiling, (pw - 4) as f64 * 2.0 * dot), level: self.shown_cpu, ceiling: self.cpu_ceiling, colors: &th.cpu }
                .draw(c, &self.cpu, plot(GRAPH_DELAY));
            if has_gpu {
                let (x, pw) = place(1);
                let memory = if let Gpu::Ready(s) = &self.card { s.memory } else { None };
                let value = if self.gpu.is_empty() { "...".into() } else { self.held("gpu", format!("{:.1}%", self.shown_gpu), now) };
                Panel { x, y: top, w: pw, h: panel_h, title: &self.with_icon("gpu", "GPU"), large: self.large("gpu", &value, (width, panel_h)), value,
                    note: memory.map_or(String::new(), gib), level: self.shown_gpu, ceiling: self.gpu_ceiling, colors: &th.gpu }
                    .draw(c, &self.gpu, plot(self.gpu_delay));
            }
            let (x, pw) = place(own - 1);
            let value = self.held("ram", format!("{:.1}%", self.shown_ram), now);
            Panel { x, y: top, w: pw, h: panel_h, title: &self.with_icon("ram", "RAM"), large: if self.memory.is_some() { self.large("ram", &value, (width, panel_h)) } else { None }, value,
                note: self.memory.map_or(self.tr("N/A", "N/D").into(), gib), level: self.shown_ram, ceiling: 100.0, colors: &th.ram }
                .draw(c, &self.ram, plot(GRAPH_DELAY));
            for (i, (key, g)) in extra.iter().enumerate() {
                let (x, pw) = place(own + i);
                let Some((history, highest)) = self.graphs.get(key) else { continue };
                // Between two readings, like the rest: the bar and the graph move without jumps.
                let level = clock.checked_sub(Duration::from_secs_f64(MODULE_DELAY)).and_then(|t| value_at(history, t)).unwrap_or(g.level);
                let color = g.color.unwrap_or(th.accent);
                let colors = [mix(th.panel, color, 0.6), color, mix(color, th.text, 0.45)];
                Panel { x, y: top, w: pw, h: panel_h, title: &self.with_icon(&format!("module:{}", key.0), &g.title), large: self.large("modules", &g.value, (width, panel_h)), value: g.value.clone(), note: g.note.clone(), level, ceiling: *highest,
                    colors: &colors }.draw(c, history, plot(MODULE_DELAY));
                if let Some(n) = self.view_key(&key.0) {
                    c.text_right(x + pw - 2, top + panel_h - 1, 5, &format!(" {n} "), th.accent);
                    self.view_areas.push((x, top, pw, panel_h, key.0.clone()));
                }
            }
            for (i, key) in ["cpu", "gpu", "ram"].into_iter().filter(|k| *k != "gpu" || has_gpu).enumerate() {
                let (x, pw) = place(i);
                let text = self.detail(key);
                let need = text.chars().count() + 2;
                // On the border: it never covers what the program shows.
                if need > 2 && need + 4 <= pw { c.text_right(x + pw - 2, top + panel_h - 1, need, &format!(" {text} "), th.text); }
            }
            let mut table_y = top + panel_h;
            // A graph without room is shown as one more value of its module.
            let mut modules: Vec<View> = self.working().cloned().collect();
            for ((id, _), g) in rest {
                if let Some(m) = modules.iter_mut().find(|m| m.card.id == *id) { m.output.data.push(Some(Datum { label: g.title.clone(), value: g.value.clone(), level: None })); }
            }
            let measuring: Vec<_> = modules.iter().filter(|m| m.output.data.iter().any(Option::is_some)).collect();
            // Boxes under the graphs and with the same gaps: each takes one or more, or several share one.
            // If the list would be left with few lines, one line per module.
            let across = if width >= BOX { panels * ((width + 1) / (BOX + 1)) } else { (panels / (BOX + 1).div_ceil(width + 1)).max(1) };
            let tall = |row: &[&View]| 2 + row.iter().map(|m| m.output.data.iter().flatten().count()).max().unwrap_or(0);
            let boxes: usize = measuring.chunks(across).map(tall).sum();
            if monitor_w > BOX + 1 && table_y + boxes + 11 + gap <= h {
                for row in measuring.chunks(across) {
                    for (m, (x, w)) in row.iter().zip(under(row.len(), panels, place)) {
                        self.draw_box(c, m, (x, table_y), (w, tall(row)));
                        if m.output.has_view() { self.view_areas.push((x, table_y, w, tall(row), m.card.id.clone())); }
                    }
                    table_y += tall(row);
                }
            } else {
                for m in measuring {
                    if table_y + 3 + gap >= h { break; }
                    self.draw_module(c, m, table_y, monitor_w);
                    table_y += 1;
                }
            }
            self.draw_table(c, now, table_y, monitor_w);
            let (x,pw)=place(0);self.layout.cpu_graph=Some((x,top,pw,panel_h));
        } else { self.layout = Layout::default(); }
        if let Some(i) = self.editing { self.draw_settings(c, i, monitor_w, top, settings_w, (width - 4) as f64 * 2.0 * dot); }
        let ascii = self.style() == Style::Ascii;
        let arrows = if ascii { self.tr("Arrows", "Flechas") } else { "↑↓" };
        let keys = if self.editing.is_some() {
            vec![("S", self.tr("close", "cerrar")), (arrows, if ascii { self.tr("choose and change", "elegir y cambiar") } else { self.tr("choose", "elegir") }),("X/Del",if !self.modules().is_empty(){self.tr("remove","quitar")}else{""}), ("←→", if ascii { "" } else { self.tr("change", "cambiar") }),
                ("Q", self.tr("quit", "salir"))]
        } else if self.typing {
            let found = if self.query.is_empty() { self.tr("name or PID", "nombre o PID").to_string() } else { format!("{} {} {}", self.matches, self.tr("of", "de"), self.rows.len()) };
            let label = self.tr("Search:", "Buscar:");
            let text = format!("{}{}", self.query, if ascii { '_' } else { '▏' });
            let (at, hint) = (label.len() + 2, format!("{found}  {}", self.tr("Enter keep  Esc clear", "Intro mantener  Esc borrar")));
            c.fill(0, h - 1, w, 1, th.panel);
            c.text(1, h - 1, w, label, th.accent);
            c.text(at, h - 1, w, &text, th.text);
            c.text(at + text.chars().count() + 2, h - 1, w, &hint, th.muted);
            Vec::new()
        } else {
            vec![("S", self.tr("settings", "ajustes")), ("V", if self.settings.gpu { self.tr("simple view", "vista simple") } else { self.tr("full view", "vista completa") }),
                ("F", if self.query.is_empty() { self.tr("search", "buscar") } else { &self.query }), ("Esc", if self.query.is_empty() { "" } else { self.tr("whole list", "lista completa") }), (arrows, self.tr("move", "mover")), ("C", "CPU"), ("G", if has_gpu { "GPU" } else { "" }), ("M", "RAM"), ("E", self.column.as_ref().map_or("", |c| &c.0)),
            ("P", "PID"), ("N", self.tr("name", "nombre")), ("Q", self.tr("quit", "salir")),
            ("I", if self.cpu_detail_enabled {self.tr("CPU view","vista CPU")}else{""}), ("+/-", self.tr("time", "tiempo")), (self.tr("Space", "Espacio"), self.tr("pause", "pausa"))]
        };
        let mut keys = keys;
        let views = self.working().filter(|m| m.output.has_view()).count().min(9);
        let numbers = if views > 1 { format!("1-{views}") } else { "1".into() };
        if views > 0 && self.editing.is_none() && !self.typing { keys.insert(3, (&numbers, self.tr("details", "detalles"))); }
        let mut x = 1;
        for (key, what) in keys.into_iter().filter(|k| !k.1.is_empty()) {
            let Some(need) = c.key(x, h - 1, key, what) else { break };
            if key == "S" { self.layout.settings_toggle = Some((x, x + need - 1, h - 1)); }
            x += need;
        }
    }

    /// Module that shows the values of that place in large characters.
    fn large_for(&self, place: &str) -> Option<&View> {
        self.working().find(|m| m.output.large.iter().any(|l| l == place))
    }
    /// The value to show: the last one for a moment, if it is also going to be large. The title and the box always agree.
    fn held(&mut self, place: &'static str, value: String, now: Instant) -> String {
        if self.large_for(place).is_none() { return value; }
        let shown = self.large.entry(place).or_insert_with(|| (now, value.clone()));
        if now.saturating_duration_since(shown.0) >= LARGE_PERIOD { *shown = (now, value); }
        shown.1.clone()
    }
    /// The value in the largest characters that fit in a panel, or None. All the panels give the same width, to match.
    fn large(&self, place: &str, value: &str, (w, h): (usize, usize)) -> Option<Large> {
        // While there is no reading yet, the dots of the wait stay in the title.
        let module = self.large_for(place).filter(|_| value.contains(|ch: char| ch.is_ascii_digit()))?;
        let output = &module.output;
        let ascii = self.style() == Style::Ascii;
        let sets = if ascii { &output.ascii } else { &output.glyphs };
        let digits = value.chars().take_while(char::is_ascii_digit).count();
        let pad = |n: usize| "0".repeat(n.saturating_sub(digits)) + value;
        // Every digit has to be drawn. Any other character can be ordinary text, on the last line.
        let text = |ch: char| (!ch.is_ascii_digit()).then(|| Glyph { width: 1, text: vec![vec![ch]], ..Glyph::default() });
        // Cells in full detail, if the window can keep them.
        let cell = |n: usize| self.tiles.iter().enumerate().filter(|(_, t)| t.0 == module.card.id).nth(n).and_then(|(i, _)| char::from_u32(FIRST_TILE + i as u32));
        let figure = |set: &HashMap<char, Vec<Vec<Option<usize>>>>, ch: char| set.get(&ch).map(|rows| Glyph { width: rows[0].len(), text: rows.iter().map(|r| r.iter().map(|n| n.and_then(cell).unwrap_or(' ')).collect()).collect(), ..Glyph::default() }).or_else(|| text(ch));
        let fit = |of: &dyn Fn(char) -> Option<Glyph>, gap: usize, room: usize| {
            let width = |text: &str| text.chars().map(|ch| of(ch).map(|g| g.width + gap)).sum::<Option<usize>>();
            let glyphs: Vec<Glyph> = value.chars().map(of).collect::<Option<_>>()?;
            let rows = glyphs.iter().map(Glyph::height).max()?;
            // The size is chosen with room for three digits and the box has it for two, so they rarely change with the load.
            // At least two rows of the graph are left below.
            let own = width(&pad(2))? + 1 - gap;
            // Cells fill their line, so they get a blank one below the title, if the graph can give it.
            let rows = rows + usize::from(gap == 0 && rows + 7 <= h);
            // The value goes on the right: the decimals and the sign stay in their place when another digit comes or goes.
            (width(&pad(3))? + 5 - gap <= room && rows + 6 <= h).then(|| Large { glow: if ascii { 0 } else { output.glow }, width: own, lead: (own + gap - 1).saturating_sub(width(value).unwrap_or(own)), gap, rows, glyphs })
        };
        // The larger ones are there because somebody asks for them: they can take almost the whole width.
        output.figures.iter().enumerate().rev().filter(|(_, set)| !ascii && self.keeps && !set.is_empty()).find_map(|(size, set)| fit(&|ch| figure(set, ch), 0, if size > 0 { w } else { w * 4 / 5 }))
            .or_else(|| sets.iter().rev().filter(|set| !set.is_empty()).find_map(|set| fit(&|ch| set.get(&ch).cloned().or_else(|| text(ch)), 1, w * 4 / 5)))
    }

    /// The module whose detailed view is open. If it is turned off, the view closes.
    fn view(&self) -> Option<&View> { let id = self.view.as_ref()?; self.working().find(|m| m.card.id == *id && m.output.has_view()) }
    /// Views are opened with a number, in the order of the modules.
    fn view_key(&self, id: &str) -> Option<usize> { self.working().filter(|m| m.output.has_view()).position(|m| m.card.id == id).map(|i| i + 1).filter(|n| *n <= 9) }
    fn open_view(&mut self, key: char) {
        let n = key as usize - '1' as usize;
        let id = self.working().filter(|m| m.output.has_view()).nth(n).map(|m| m.card.id.clone());
        self.view = id;
    }
    /// Detailed view of a module: what matters most in cards, its charts, and its facts in groups.
    /// All the boxes share their lines, so there is nothing between them.
    fn draw_view(&self, c: &mut Canvas, m: &View) {
        let (w, h) = (c.width, c.height);
        let th = c.theme;
        let ascii = self.style() == Style::Ascii;
        c.fill(0, 0, w, 1, th.panel);
        let name = self.own(&m.card.name).to_uppercase();
        let name = if self.is_paused() { format!("{name} | {}", self.tr("PAUSED", "PAUSA")) } else { name };
        if c.label.is_some() { c.pair(0, 0, (PROGRAM, &name), 3, th.accent); } else { c.text(1, 0, w - 1, &format!("{PROGRAM} / {name}"), th.text); }
        let back = c.key(1, h - 1, "Esc", self.tr("back", "volver")).unwrap_or(0);
        c.key(1 + back, h - 1, self.tr("Space", "Espacio"), self.tr("pause", "pausa"));
        let charts: Vec<&Chart> = m.output.charts.iter().flatten().collect();
        let cards: Vec<&Highlight> = m.output.cards.iter().flatten().collect();
        // Groups with something inside. Without titles, or without room for them, a single table.
        let all: Vec<(&str, String)> = m.output.facts.iter().flatten().map(|(a, b)| (a.as_str(), b.clone())).collect();
        let mut groups: Vec<(&str, Vec<(&str, String)>)> = m.output.groups.iter().enumerate().filter_map(|(i, title)| {
            let own: Vec<_> = m.output.facts.iter().skip(i * GROUP).take(GROUP).flatten().map(|(a, b)| (a.as_str(), b.clone())).collect();
            Some((title.as_deref()?, own)).filter(|g| !g.1.is_empty())
        }).collect();
        // Charts side by side while they are wide enough. Without charts, the columns are those of the cards.
        let columns = charts.len().min((w / 36).max(1)).max(1);
        let width = (w - 1 - columns) / columns;
        let place = |i: usize| { let x = 1 + i * (width + 1); (x, if i + 1 == columns { w - 1 - x } else { width }) };
        // How many of that width go in a row: the same for each chart.
        let fit = |count: usize, need: usize| if width >= need { count.min(columns * ((width + 1) / (need + 1))) } else { count.min((columns / (need + 1).div_ceil(width + 1)).max(1)) };
        let (top, bottom) = (1 + gap(h), h - 1 - gap(h));
        const LOW: usize = 8; // a chart with its border, its scale and its labels
        let mut free = (bottom - top).saturating_sub(if charts.is_empty() { 0 } else { LOW });

        let widest = groups.iter().map(|g| fact_width(&g.1).saturating_sub(4).max(24)).max().unwrap_or(0) + 4;
        // In equal parts of the whole width if they fit. If not, like the cards.
        let part = |count: usize| (w - 1).checked_div(count).map_or(0, |n| n.saturating_sub(1));
        let equal = |count: usize| (0..count).map(|i| { let x = 1 + i * (part(count) + 1); (x, if i + 1 == count { w - 1 - x } else { part(count) }) }).collect::<Vec<_>>();
        let even = part(groups.len()) >= widest;
        let across = if even { groups.len() } else { fit(groups.len(), widest).max(1) };
        let tall = |row: &[(&str, Vec<(&str, String)>)]| 2 + row.iter().map(|g| g.1.len()).max().unwrap_or(0);
        let grouped: usize = groups.chunks(across).map(|row| tall(row) - 1).sum::<usize>() + 1;
        let single = if all.is_empty() { 0 } else { 2 + all.len().div_ceil(((w - 6) / fact_width(&all)).max(1)) };
        if groups.is_empty() || grouped > free { groups.clear(); }
        let facts_h = if groups.is_empty() { if charts.is_empty() && cards.is_empty() { bottom - top } else { single.min(free) } } else { grouped };
        free -= facts_h.min(free);
        const CARD: usize = 28;
        let cards_even = part(cards.len()) >= CARD;
        let cards_across = if cards_even { cards.len() } else { fit(cards.len(), CARD).max(1) };
        let card_rows = cards.len().div_ceil(cards_across).min(free / 3);

        // First where each one goes, then the lines that they share, and last what is inside.
        enum Inside<'a> { Card(&'a Highlight), Chart(&'a Chart), Facts(&'a str, &'a [(&'a str, String)]) }
        let mut boxes: Vec<((usize, usize, usize, usize), Inside)> = vec![];
        // A box goes up to the line where the next one starts.
        let last = w - 2;
        let until = |(x, w): (usize, usize)| (x, (x + w + 1).min(last));
        let mut y = top;
        for row in cards.chunks(cards_across).take(card_rows) {
            let places = if cards_even { equal(row.len()) } else { under(row.len(), columns, place) };
            for (card, at) in row.iter().zip(places) { let (x0, x1) = until(at); boxes.push(((x0, x1, y, y + 3), Inside::Card(card))); }
            y += 3;
        }
        let end = if facts_h > 2 { bottom - facts_h } else { bottom - 1 }; // line under the charts
        let rows = charts.len().div_ceil(columns).min((end.saturating_sub(y) / LOW).max(1));
        for (i, chart) in charts.iter().enumerate().take(columns * rows) {
            let (x0, x1) = until(place(i % columns));
            let line = |i: usize| if i == rows { end } else { y + i * (end.saturating_sub(y) / rows) };
            let (from, to) = (line(i / columns), line(i / columns + 1));
            if to >= from + 3 { boxes.push(((x0, x1, from, to), Inside::Chart(chart))); }
        }
        let mut y = end;
        if groups.is_empty() && facts_h > 2 { boxes.push(((1, last, y, y + facts_h - 1), Inside::Facts("", &all))); }
        for row in groups.chunks(across) {
            let places = if even { equal(row.len()) } else { under(row.len(), columns, place) };
            for ((title, facts), at) in row.iter().zip(places) { let (x0, x1) = until(at); boxes.push(((x0, x1, y, y + tall(row) - 1), Inside::Facts(title, facts))); }
            y += tall(row) - 1;
        }
        let cells: Vec<_> = boxes.iter().map(|b| b.0).collect();
        for &(x0, x1, y0, y1) in &cells { c.fill(x0, y0, x1 - x0 + 1, y1 - y0 + 1, th.panel); }
        grid(c, &cells, ascii);
        for ((x0, x1, y0, y1), inside) in boxes {
            let (x, w) = (x0 + 2, x1 - x0 - 3);
            let title = |c: &mut Canvas, text: &str| if !text.is_empty() { c.tag(x, y0, w, &text.to_uppercase(), th.accent); };
            match inside {
                Inside::Card(card) => {
                    title(c, &card.title);
                    c.text(x, y0 + 1, w, &card.first, th.text);
                    match card.level {
                        Some(level) => draw_bar(c, x, y0 + 2, w, level / 100.0, |_| th.cpu[0], th.panel, self.style()),
                        None => c.text(x, y0 + 2, w, &card.second, th.muted),
                    }
                }
                Inside::Chart(chart) => self.draw_chart(c, chart, (x0, x1, y0, y1)),
                Inside::Facts(name, facts) => { draw_facts(c, (x0, x1, y0, y1), facts); title(c, name); }
            }
        }
    }
    fn draw_chart(&self, c: &mut Canvas, chart: &Chart, (x0, x1, y0, y1): (usize, usize, usize, usize)) {
        let th = c.theme;
        let style = self.style();
        let color = |mark: Mark| match mark { Mark::Plain => th.accent, Mark::Plus => th.cpu[0], Mark::Minus => th.gpu[1] };
        c.fill(x0 + 1, y0 + 1, x1 - x0 - 1, y1 - y0 - 1, th.panel);
        // On the border: the title, the value and, if there is room, what each color is.
        c.tag(x0 + 2, y0, x1 - x0 - 3, &chart.title.to_uppercase(), th.accent);
        let from = x0 + 4 + chart.title.chars().count() + usize::from(c.label.is_some());
        // Of the value, only the parts (apart by two spaces) that fit whole: half a number is a wrong number.
        let room = (x1 - 1).saturating_sub(from);
        let mut value = chart.value.as_str();
        while value.chars().count() >= room { match value.rfind("  ") { Some(cut) => value = value[..cut].trim_end(), None => break } }
        if c.label.is_some() { c.text(from - 1, y0, 1, " ", th.text); }
        c.text(from, y0, room, &format!("{value} "), th.text);
        let used: Vec<(Mark, &String)> = [Mark::Plain, Mark::Plus, Mark::Minus].into_iter().zip(&chart.legend).filter(|(mark, _)| chart.bars.iter().any(|b| b.1 == *mark)).collect();
        let need: usize = used.iter().map(|(_, t)| t.chars().count() + 3).sum::<usize>() + 1;
        if !used.is_empty() && from + value.chars().count() + need + 3 < x1 {
            let mut at = x1 - 1 - need;
            c.text(at, y0, 1, " ", th.muted);
            for (mark, text) in used {
                c.text(at + 1, y0, 1, if style == Style::Ascii { "#" } else { "■" }, color(mark));
                c.text(at + 2, y0, 20, &format!(" {text} "), th.muted);
                at += text.chars().count() + 3;
            }
        }
        let axis = chart.axis.iter().map(|a| a.chars().count()).max().unwrap_or(0);
        let (left, right, top, low) = (x0 + 2 + axis + usize::from(axis > 0), x1 - 1, y0 + 1, y1 - 1);
        if right <= left + 4 || low <= top + 1 || chart.bars.is_empty() { return; }
        let (width, rows) = (right - left, low - top);
        // Lines of the scale, from the top to the bottom. If the chart is low, only those that fit apart.
        let last = chart.axis.len().saturating_sub(1).max(1);
        let step = (1..=last).find(|s| last % s == 0 && (rows - 1) * s / last >= 2).unwrap_or(last);
        for (i, text) in chart.axis.iter().enumerate().step_by(step) {
            let y = top + i * (rows - 1) / last;
            c.text_right(left - 1, y, axis, text, th.muted);
            for x in left..right { c.put(x, y, if style == Style::Ascii { '-' } else { '─' }, mix(th.panel, th.line, 0.6), th.panel); }
        }
        // In braille each cell has two columns. If there are more bars than columns, the last ones.
        let (side, tall) = match style { Style::Fine => (2, 4), Style::Blocks => (1, 2), Style::Ascii => (1, 1) };
        let columns = width * side;
        let bars = &chart.bars[chart.bars.len().saturating_sub(columns)..];
        let each = columns / bars.len();
        // Few bars go apart and all alike. Many are a line that goes on.
        let wide = if bars.len() < CHART_LINE && each > side { Some(each - 1) } else { None };
        let mut heights = vec![(0usize, Mark::Plain); columns];
        for (i, (level, mark)) in bars.iter().enumerate() {
            let from = i * columns / bars.len();
            let to = wide.map_or((i + 1) * columns / bars.len(), |w| from + w);
            let filled = ((level / 100.0 * (rows * tall) as f64).round() as usize).max(usize::from(*level > 0.0));
            heights[from..to].fill((filled, *mark));
        }
        for (x, pair) in heights.chunks(side).enumerate() {
            for row in 0..rows {
                let base = (rows - 1 - row) * tall;
                let part = |i: usize| pair.get(i).map_or(0, |h| h.0.saturating_sub(base).min(tall));
                let Some(mark) = pair.iter().find(|h| h.0 > base).map(|h| h.1) else { continue };
                // A little darker towards the bottom, like the graphs.
                let fg = mix(th.panel, color(mark), 0.6 + 0.4 * (rows - row) as f64 / rows as f64);
                let ch = match style {
                    Style::Fine => char::from_u32(0x2800 + (0..2).flat_map(|i| &DOTS[i][..part(i)]).fold(0, |bits, bit| bits | bit)).unwrap_or(' '),
                    Style::Blocks => if part(0) == 2 { '█' } else { '▄' },
                    Style::Ascii => '#',
                };
                c.put(left + x, top + row, ch, fg, th.panel);
            }
        }
        // The trend goes over the bars, one point per column.
        if chart.trend.len() > 1 {
            let level = |x: f64| { // from 0 to 1 along the chart
                let at = x * (chart.trend.len() - 1) as f64;
                let (i, k) = (at as usize, at.fract());
                let next = chart.trend.get(i + 1).copied().unwrap_or(chart.trend[i]);
                chart.trend[i] + (next - chart.trend[i]) * k
            };
            let dot = |i: usize| ((100.0 - level(i as f64 / (columns - 1).max(1) as f64)) / 100.0 * (rows * 4 - 1) as f64).round() as usize;
            let mut before = dot(0);
            for x in 0..width {
                // Each step is joined to the one before, so that a steep line has no gaps.
                let mut bits = vec![0u32; rows];
                let mut at = before;
                for s in 0..side {
                    at = dot(x * side + s);
                    for d in if at > before { before + 1..=at } else if at < before { at..=before - 1 } else { at..=at } { bits[d / 4] |= DOTS[s][3 - d % 4]; }
                    before = at;
                }
                match style {
                    Style::Fine => for (row, bits) in bits.iter().enumerate().filter(|(_, b)| **b != 0) { c.put(left + x, top + row, char::from_u32(0x2800 + bits).unwrap_or(' '), th.text, th.panel); },
                    Style::Blocks => c.put(left + x, top + at / 4, '─', th.text, th.panel),
                    Style::Ascii => c.put(left + x, top + at / 4, '~', th.text, th.panel),
                }
            }
        }
        // The first label goes at the left and the last one at the right.
        let last = chart.labels.len().saturating_sub(1).max(1);
        let mut free = left;
        for (i, label) in chart.labels.iter().enumerate() {
            let long = label.chars().count();
            let at = (left + i * width / last).saturating_sub(if i == 0 { 0 } else if i == last { long } else { long / 2 });
            if at >= free && at + long <= right { c.text(at, low, long, label, th.muted); free = at + long + 1; }
        }
    }
    /// Every logical processor in one grid that fills the window. The cells share their lines and take a tint with the load.
    fn draw_cpu_detail(&mut self, c: &mut Canvas, now: Instant) {
        let (w, h) = (c.width, c.height);
        let th = c.theme;
        self.layout = Layout::default();
        c.fill(0, 0, w, 1, th.panel);
        c.tag(0, 0, 16, "< General", th.accent);
        c.text(18, 0, w.saturating_sub(18), if self.is_paused() { self.tr("CPU | PAUSED", "CPU | PAUSA") } else { "CPU" }, th.text);
        let mut end = 1;
        for (key, what) in [("Esc / I", self.tr("back", "volver")), ("+/-", self.tr("time", "tiempo")), (self.tr("Space", "Espacio"), self.tr("pause", "pausa"))] { end += c.key(end, h - 1, key, what).unwrap_or(0); }
        let Some(info) = self.cpu_detail.as_ref() else {
            c.text(2, 2, w - 4, if self.is_paused() { self.tr("Paused: press Space to resume", "En pausa: pulsa Espacio para continuar") } else { self.tr("Reading CPU details...", "Leyendo datos de CPU...") }, th.muted);
            return;
        };
        if self.graph_clock.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(60)) { self.graph_clock = Some(now); }
        let clock = self.paused.unwrap_or(self.graph_clock.unwrap_or(now));
        let epoch = *self.epoch.get_or_insert(now);
        let dot = ZOOM[self.settings.graph_time - 1];
        let style = self.style();

        let total = info.logical.max(info.usages.len()).clamp(1, 256);
        let number = |name: &'static str, v: Option<u64>| v.map(|v| (name, v.to_string()));
        let cache = |name: &'static str, v: Option<u64>| v.map(|v| (name, if v >= 1024 { format!("{:.1} MiB", v as f64 / 1024.0) } else { format!("{v} KiB") }));
        let up = info.uptime_secs;
        let facts: Vec<(&str, String)> = [number(self.tr("Cores", "Núcleos"), info.physical.map(|n| n as u64)), number(self.tr("Logical", "Lógicos"), Some(info.logical as u64)),
            info.base_mhz.map(|v| (self.tr("Base speed", "Velocidad base"), format!("{:.2} GHz", f64::from(v) / 1000.0))),
            number(self.tr("Processes", "Procesos"), Some(self.rows.len() as u64)), number(self.tr("Threads", "Hilos"), info.threads), number(self.tr("Handles", "Identificadores"), info.handles),
            Some((self.tr("Uptime", "Tiempo activo"), format!("{}:{:02}:{:02}:{:02}", up / 86400, up / 3600 % 24, up / 60 % 60, up % 60))),
            cache("L1", info.l1_kb), cache("L2", info.l2_kb), cache("L3", info.l3_kb), number("Sockets", info.sockets.map(|n| n as u64))].into_iter().flatten().collect();
        let (grid_y, grid_w) = (2 + gap(h), w - 2);
        let plan = cpu_plan(total, facts.len(), grid_w, h - 1 - gap(h) - grid_y);
        let (cols, rows) = (plan.cols, plan.rows);
        let pages = total.div_ceil(cols * rows);
        self.cpu_page = self.cpu_page.min(pages - 1);
        let start = self.cpu_page * cols * rows;
        let shown = (total - start).min(cols * rows);
        let edge_x = |i: usize| 1 + i * (grid_w - 1) / cols;
        let edge_y = |i: usize| grid_y + i * ((plan.height - 1) / rows);
        // Lines of each cell: left, right, top and bottom. All alike; what is left over is for the table of facts.
        let cells: Vec<_> = (0..shown).map(|i| (edge_x(i % cols), edge_x(i % cols + 1), edge_y(i / cols), edge_y(i / cols + 1))).collect();
        let table = if plan.beside { Some((edge_x(total % cols), edge_x(cols), edge_y(rows - 1), edge_y(rows))) }
            else { (plan.strip > 0).then(|| (1, grid_w, edge_y(rows), h - 2 - gap(h))) };

        let mut frames = cells.clone();
        frames.extend(table);
        grid(c, &frames, style == Style::Ascii);

        let none = VecDeque::new();
        for (i, &(x0, x1, y0, y1)) in cells.iter().enumerate() {
            let (cell_w, cell_h) = (x1 - x0 - 1, y1 - y0 - 1);
            let value = info.usages.get(start + i).copied().flatten();
            let load = value.unwrap_or(0.0);
            let heat = ramp(&th.cpu, load / 100.0);
            // A tint in few steps: enough to find the busy ones at a glance without repainting the cell all the time.
            c.theme.panel = mix(th.panel, heat, (load / 10.0).round() / 10.0 * 0.22);
            c.fill(x0 + 1, y0 + 1, cell_w, cell_h, c.theme.panel);
            let plot = Plot { style, clock, epoch, dot, delay: GRAPH_DELAY };
            let history = self.cpu_histories.get(start + i).unwrap_or(&none);
            // The graph goes from line to line: a panel without its own border.
            let area = Panel { x: x0.saturating_sub(1), y: y0, w: cell_w + 4, h: cell_h + 2, title: "", large: None, value: String::new(), note: String::new(), level: load, ceiling: 100.0, colors: &th.cpu };
            if style == Style::Fine { area.draw_fine(c, history, plot, cell_h); } else { area.draw_blocks(c, history, plot, cell_h); }
            c.theme = th;
            c.text(x0 + 1, y0, cell_w, &format!(" {:02} ", start + i + 1), th.muted);
            let text = value.map_or(" -- ".into(), |v| format!(" {v:.0}% "));
            c.text_right(x1, y0, cell_w - 4, &text, mix(th.text, heat, 0.7));
        }

        let speed = self.speed().or_else(|| info.current_mhz.map(|v| format!("{:.2} GHz", f64::from(v) / 1000.0))).map_or(String::new(), |s| format!("  {s}"));
        let usage = format!("{:.1}%{speed}  {:.0} s", self.shown_cpu, (cells[0].1 - cells[0].0 - 1) as f64 * 2.0 * dot);
        c.text(1, 1 + gap(h), w.saturating_sub(usage.len() + 4), &info.name, th.text);
        c.text_right(w - 1, 1 + gap(h), w - 2, &usage, th.accent);
        if let Some(area) = table { draw_facts(c, area, &facts); }
        if pages > 1 { c.key(end, h - 1, self.tr("PgUp/PgDn", "RePág/AvPág"), &format!("{} {}/{pages}", self.tr("page", "página"), self.cpu_page + 1)); }
    }
    fn draw_title(&self, c: &mut Canvas, now: Instant) {
        let th = c.theme;
        let w = c.width;
        let ascii = self.style() == Style::Ascii;
        let note = self.tr("read-only", "solo lectura");
        if c.label.is_some() { if w >= NOTE { c.pair(0, 0, (PROGRAM, note), 2, th.accent); } else { c.block(0, 0, w, PROGRAM, th.accent, true); } }
        else { c.text(1, 0, w, PROGRAM, th.text); if w >= NOTE { c.text(8, 0, w, note, th.muted); } }
        let (label, color) = if self.stopped { (self.tr("SAMPLING STOPPED", "CAPTURA DETENIDA").to_string(), th.cpu[2]) }
        else if self.paused.is_some() { (self.tr("PAUSED", "EN PAUSA").to_string(), th.cpu[1]) }
        else {
            // Heartbeat: lights up with each sample and fades.
            let age = self.last_sample.map_or(9.0, |t| now.saturating_duration_since(t).as_secs_f64());
            let mark = if ascii { '*' } else { '●' };
            c.put(w - 2, 0, mark, mix(th.fresh, th.line, age * 1.3), th.bg);
            let extra = if self.incomplete { self.tr(" | incomplete", " | incompleta") } else { "" };
            (format!("{} {} | {:.1} ms{extra}", self.tr("sample", "muestra"), self.sequence, self.sample_ms), th.muted)
        };
        c.text_right(w - 3, 0, w.saturating_sub(32), &label, color);
    }

    /// One line with what a module measures, drawn like the rest of the panel.
    fn draw_module(&self, c: &mut Canvas, m: &View, y: usize, w: usize) {
        let th = c.theme;
        c.fill(1, y, w - 2, 1, th.panel);
        let name = self.with_icon(&format!("module:{}", m.card.id), &self.own(&m.card.name).to_uppercase());
        c.tag(1, y, w - 3, &name, th.accent);
        let mut x = 4 + name.chars().count();
        for (i, Datum { label, value, level }) in m.output.data.iter().enumerate().filter_map(|(i, d)| Some((i, d.as_ref()?))) {
            // A fixed place for the value, so the rest does not move when it changes length.
            let field = value.chars().count().max(10);
            let need = label.chars().count() + 1 + field + if level.is_some() { SPARK + 2 } else { 0 };
            if x + need > w - 2 { break; }
            c.text(x, y, w, label, th.muted);
            x += label.chars().count() + 1;
            c.text(x, y, field, value, th.text);
            x += field;
            if let Some(level) = *level {
                self.draw_level(c, (m.card.id.clone(), i), level, x + 1, y, SPARK);
                x += SPARK + 2;
            }
            x += 1;
        }
    }
    /// The same in a box, with one line per value and its graph up to the edge.
    fn draw_box(&self, c: &mut Canvas, m: &View, (x, y): (usize, usize), (w, h): (usize, usize)) {
        let th = c.theme;
        frame(c, (x, y), (w, h), self.style() == Style::Ascii);
        c.tag(x + 2, y, w - 4, &self.with_icon(&format!("module:{}", m.card.id), &self.own(&m.card.name).to_uppercase()), th.accent);
        // How to open its detailed view: with the word if there is room.
        if let Some(n) = self.view_key(&m.card.id) {
            let word = format!(" {n} {} ", self.tr("details", "detalles"));
            let used = self.own(&m.card.name).chars().count() + 9;
            let text = if used + word.chars().count() < w { word } else { format!(" {n} ") };
            let at = (x + w - 2).saturating_sub(text.chars().count());
            c.text(at, y, 16, &text, th.muted);
            c.text(at + 1, y, 1, &n.to_string(), th.accent);
        }
        let data = || m.output.data.iter().enumerate().filter_map(|(i, d)| Some((i, d.as_ref()?)));
        let names = data().map(|(_, d)| d.label.chars().count()).max().unwrap_or(0);
        let values = data().map(|(_, d)| d.value.chars().count()).max().unwrap_or(0).max(10);
        for (line, (i, Datum { label, value, level })) in data().enumerate() {
            let y = y + 1 + line;
            c.text(x + 2, y, w - 4, label, th.muted);
            let at = x + 3 + names;
            c.text(at, y, (x + w - 2).saturating_sub(at), value, th.text);
            let at = at + values + 1;
            if let Some(level) = level.filter(|_| at + 4 <= x + w - 2) { self.draw_level(c, (m.card.id.clone(), i), level, at, y, x + w - 2 - at); }
        }
    }
    fn draw_level(&self, c: &mut Canvas, key: (String, usize), level: f64, x: usize, y: usize, w: usize) {
        let th = c.theme;
        if self.style() == Style::Fine { self.draw_spark(c, key, x, y, w); }
        else { draw_bar(c, x, y, w, level / 100.0, |t| ramp(&th.gpu, t), th.panel, self.style()); }
    }
    fn draw_spark(&self, c: &mut Canvas, key: (String, usize), x: usize, y: usize, w: usize) {
        let th = c.theme;
        let Some(history) = self.levels.get(&key) else { return };
        // The newest level is on the right.
        for cell in 0..w {
            let level = |side: usize| (history.len() + cell * 2 + side).checked_sub(w * 2).and_then(|i| history.get(i)).copied();
            let mut bits = 0;
            for side in 0..2 {
                let Some(v) = level(side) else { continue };
                for bit in &DOTS[side][..((v / 25.0).ceil() as usize).clamp(1, 4)] { bits |= bit; }
            }
            let ch = char::from_u32(0x2800 + bits).unwrap_or(' ');
            c.put(x + cell, y, ch, ramp(&th.gpu, level(1).or(level(0)).unwrap_or(0.0) / 100.0), th.panel);
        }
    }

    fn draw_table(&mut self, c: &mut Canvas, now: Instant, y: usize, w: usize) {
        let th = c.theme;
        let style = self.style();
        let ascii = style == Style::Ascii;
        let list_h = c.height - y - 2 - gap(c.height);
        // Bars take what is left after the name and numbers.
        let has_gpu = self.has_gpu();
        // The column of a module goes last, if there is room, with a bar when it has numbers.
        let column = self.column.take();
        let base = if has_gpu { 62 } else { 58 };
        let extra = column.as_ref().filter(|_| w >= base + 13);
        let bars = extra.is_some_and(|c| c.1.values().any(|v| v.number.is_some()));
        let free = w.saturating_sub(base + if extra.is_some() { 11 } else { 0 });
        let bar = (free / (if has_gpu { 4 } else { 3 } + usize::from(bars))).min(if has_gpu { 22 } else { 26 });
        let right = w - 2;
        let extra_x = if extra.is_some() { right - (if bars { bar } else { 0 } + 11) } else { right };
        let ram_right = if extra.is_some() { extra_x - 1 } else { right };
        let ram_x = extra_x - (bar + 11);
        let gpu_x = if has_gpu { ram_x - (bar + 9) } else { ram_x };
        let cpu_x = gpu_x - (bar + 9);
        let pid_x = cpu_x - 8;
        let icons = self.icon("process").is_some() || self.rows.iter().any(|r| r.icon.is_some());
        self.layout = Layout { list_y: y + 1, list_h, pid_x, cpu_x, gpu_x, ram_x, extra_x: if extra.is_some() { extra_x } else { w }, list_w: w, set: Rows::default(), settings_toggle: None, cpu_graph:None, back: None };
        c.fill(1, y, w - 2, 1, th.panel);
        let arrow = match (ascii, self.descending) { (true, true) => "v", (true, false) => "^", (false, true) => "▼", (false, false) => "▲" };
        let title = |sort: Sort, name: &str| if self.sort == sort { (format!("{name} {arrow}"), th.accent) } else { (name.to_string(), th.muted) };
        let some = if self.query.is_empty() { String::new() } else { format!("{}/", self.matches) };
        let count = format!("{} ({some}{}{})", self.tr("PROCESS", "PROCESO"), self.rows.len(), if self.truncated { "+" } else { "" });
        let (s, color) = title(Sort::Name, &count);
        c.text(2, y, pid_x - 3, &s, color);
        let extra_name = extra.map_or("", |c| c.0.as_str());
        for (sort, name, right) in [(Sort::Pid, "PID", cpu_x - 1), (Sort::Cpu, "CPU", gpu_x - 1), (Sort::Gpu, "GPU", ram_x - 1), (Sort::Ram, "RAM MiB", ram_right), (Sort::Module, extra_name, right)] {
            if sort == Sort::Gpu && !has_gpu || sort == Sort::Module && extra.is_none() { continue; }
            let (s, color) = title(sort, name);
            c.text_right(right, y, 12, &s, color);
        }
        let list = &self.rows[..self.matches];
        let max_ram = list.iter().map(|r| r.shown_ram).fold(1.0, f64::max);
        let max_cpu = list.iter().map(|r| r.shown_cpu).fold(5.0, f64::max);
        let max_gpu = list.iter().map(|r| r.shown_gpu).fold(5.0, f64::max);
        let number = |pid: u32| extra.and_then(|c| c.1.get(&pid)).and_then(|v| v.number);
        let max_extra = list.iter().filter_map(|r| number(r.pid)).fold(f64::MIN_POSITIVE, f64::max);
        let selected = self.selected_index();
        let missing = self.tr("N/A", "N/D");
        let first = self.shown_top.round() as usize;
        for (line, (i, r)) in list.iter().enumerate().skip(first).take(list_h).enumerate() {
            let y = y + 1 + line;
            let bg = if selected == Some(i) { th.selected } else if i % 2 == 0 { th.bg } else { mix(th.bg, th.panel, 0.6) };
            c.fill(1, y, w - 2, 1, bg);
            let age = r.born.map_or(FRESH_SECS, |t| now.saturating_duration_since(t).as_secs_f64());
            let name_x = if icons { 4 } else { 2 };
            // The space after it has the same color: a font can draw the icon over both, and some consoles paint by colors.
            if let Some(icon) = r.icon { c.put(2, y, icon, th.accent, bg); c.put(3, y, ' ', th.accent, bg); }
            c.text(name_x, y, pid_x - 1 - name_x, &r.name, mix(th.fresh, th.text, age / FRESH_SECS));
            if let Some(cell) = extra.and_then(|c| c.1.get(&r.pid)) {
                if let Some(n) = cell.number { draw_bar(c, extra_x, y, bar, n / max_extra, |_| th.accent, bg, style); }
                c.text_right(right, y, 9, &cell.text, if cell.number == Some(0.0) { th.muted } else { th.text });
            }
            c.text_right(cpu_x - 1, y, 7, &r.pid.to_string(), th.muted);
            let heat = ramp(&th.cpu, r.shown_cpu / 50.0);
            match r.cpu {
                Some(_) => {
                    draw_bar(c, cpu_x, y, bar, r.shown_cpu / max_cpu, |_| heat, bg, style);
                    let color = if r.shown_cpu < 0.05 { th.muted } else { mix(th.text, heat, 0.6) };
                    c.text_right(gpu_x - 1, y, 7, &format!("{:.1}%", r.shown_cpu), color);
                }
                None => c.text_right(gpu_x - 1, y, 7, if r.readable { "..." } else { missing }, th.muted),
            }
            if has_gpu {
                let heat = ramp(&th.gpu, r.shown_gpu / 50.0);
                draw_bar(c, gpu_x, y, bar, r.shown_gpu / max_gpu, |_| heat, bg, style);
                let color = if r.shown_gpu < 0.05 { th.muted } else { mix(th.text, heat, 0.6) };
                c.text_right(ram_x - 1, y, 7, &if self.gpu.is_empty() { "...".into() } else { format!("{:.1}%", r.shown_gpu) }, color);
            }
            match r.ram {
                Some(_) => {
                    draw_bar(c, ram_x, y, bar, r.shown_ram / max_ram, |t| ramp(&th.ram, t * 0.8), bg, style);
                    c.text_right(ram_right, y, 9, &format!("{:.1}", r.shown_ram / 1048576.0), th.text);
                }
                None => c.text_right(ram_right, y, 9, missing, th.muted),
            }
        }
        if self.matches > list_h && list_h > 0 {
            let size = (list_h * list_h / self.matches).max(1);
            let travel = (self.matches - list_h) as f64;
            let at = ((list_h - size) as f64 * (self.shown_top / travel).min(1.0)).round() as usize;
            for i in 0..list_h {
                let on = (at..at + size).contains(&i);
                if ascii { c.put(w - 1, y + 1 + i, if on { '#' } else { '|' }, if on { th.accent } else { th.line }, th.bg); }
                else { c.put(w - 1, y + 1 + i, ' ', th.text, if on { mix(th.line, th.accent, 0.5) } else { th.panel }); }
            }
        } else if self.rows.is_empty() {
            c.text(2, y + 1, w, self.tr("Taking the first sample...", "Tomando la primera muestra..."), th.muted);
        } else if self.matches == 0 {
            c.text(2, y + 1, w, self.tr("No process matches. Esc shows them all.", "Ningún proceso coincide. Esc los muestra todos."), th.muted);
        }
        self.column = column;
    }
}

/// The name in dots. Turned upside down it reads the same: the d becomes the p. Two rows make a line of cells.
const LOGO: [&str; 11] = [
    "....#........................",
    "....#.........#..............",
    "....#.........#..............",
    ".####..###..###....###..####.",
    "#...#.#...#...#...#...#.#...#",
    "#...#.#...#...#...#...#.#...#",
    "#...#.#...#...#...#...#.#...#",
    ".####..###....###..###..####.",
    "..............#.........#....",
    "..............#.........#....",
    "........................#....",
];
impl App {
    /// The window is too small for the panel: what this is, and the size it needs. What does not fit is left out.
    fn draw_card(&mut self, c: &mut Canvas) {
        self.small = true;
        let (th, w, h) = (c.theme, c.width, c.height);
        c.fill(0, 0, w, h, th.bg);
        let about = [(self.tr("dotop, task monitor for the terminal", "dotop, monitor de tareas para la terminal").to_string(), th.text), (format!("{} | AGPL-3.0 | \u{a9} 2026 Exequiel Gualtieri", env!("CARGO_PKG_VERSION")), th.muted),
            ("rust-terminal-task-monitor.netlify.app".to_string(), th.muted)];
        let first = match self.look { _ if self.style() != Style::Fine => None, Look::Own => Some(LOGO_FONT), Look::Memory => Some(MEMORY_ICONS), _ => None };
        let (logo_w, logo_h) = (if first.is_some() { 28 } else { LOGO[0].len() }, LOGO.len().div_ceil(2));
        let logo = if w >= logo_w + 2 && h > logo_h { logo_h } else { 0 };
        // The name first, then its version and then the page. The last line is always the size.
        let lines = about.iter().take_while(|(s, _)| s.chars().count() <= w).count().min(h.saturating_sub(logo + 1));
        let gaps = h.saturating_sub(logo + lines + 1).min(2);
        // The space that is left goes above and below by the golden ratio.
        let mut y = h.saturating_sub(logo + lines + 1 + gaps) * 382 / 1000;
        let left = w.saturating_sub(logo_w) / 2;
        // Not the exact color of the text: dots in it are taken for the line of a trend.
        let colors = [th.accent, mix(th.text, th.bg, 0.12), th.cpu[1]];
        if let Some(first) = first {
            for (row, line) in FINE_LOGO.lines().take(logo).enumerate() {
                for (x, n) in line.bytes().enumerate().filter(|(_, n)| *n >= b'0') {
                    let color = colors[match x { 0..=5 | 22.. => 0, 12..=15 => 2, _ => 1 }];
                    c.put(left + x, y + row, char::from_u32(first + u32::from(n - b'0')).unwrap_or(' '), color, th.bg);
                }
            }
        }
        for row in 0..if first.is_some() { 0 } else { logo } {
            for x in 0..LOGO[0].len() {
                let on = |y: usize| LOGO.get(y).is_some_and(|r| r.as_bytes()[x] == b'#');
                let ch = match (on(row * 2), on(row * 2 + 1), self.style()) {
                    (false, false, _) => continue,
                    (true, true, Style::Fine) => '\u{28ff}', (true, false, Style::Fine) => '\u{281b}', (false, true, Style::Fine) => '\u{28e4}',
                    (true, true, Style::Blocks) => '\u{2588}', (true, false, Style::Blocks) => '\u{2580}', (false, true, Style::Blocks) => '\u{2584}',
                    (true, true, _) => '#', (true, false, _) => '\'', (false, true, _) => '.',
                };
                c.put(left + x, y + row, ch, colors[match x / 6 { 0 | 4 => 0, 2 => 2, _ => 1 }], th.bg);
            }
        }
        if logo > 0 && self.style() != Style::Ascii { c.glow(y, logo); }
        y += logo + usize::from(gaps == 2);
        let mut centered = |y: usize, s: &str, fg: Rgb| { let n = s.chars().count(); c.text(w.saturating_sub(n) / 2, y, w, s, fg); };
        for (s, fg) in &about[..lines] { centered(y, s, *fg); y += 1; }
        centered(y + usize::from(gaps > 0), &format!("{} ({MIN_WIDTH}x{MIN_HEIGHT})", self.tr("Enlarge the window", "Agranda la ventana")), th.accent);
        // The exact background, as the light around the logo ends in it.
        let flat = Canvas::near(th.bg);
        for cell in c.cells.iter_mut().filter(|cell| cell.bg == flat) { cell.bg = th.bg; }
    }
    fn draw_settings(&mut self, c: &mut Canvas, chosen: usize, x: usize, y: usize, w: usize, seconds: f64) {
        const FIELD: usize = 24; // "< " + 18 + " >"
        let th = c.theme;
        let lines = c.height - y - 2 - gap(c.height);
        let gap=0;
        c.fill(x, y, w, lines + 1, th.panel);
        c.tag(x + 1, y, w - 2, self.tr("SETTINGS", "AJUSTES"), th.accent);
        // The last line is for the note about the file, if there is room.
        let rows=self.drawer_rows();
        let total=rows.len();
        let lines=lines.saturating_sub(gap);
        // What the chosen module is for goes in a box at the bottom. In a low window, in that last line.
        let module = match rows[chosen.min(total - 1)] { DrawerRow::Module(m) | DrawerRow::Update(m) | DrawerRow::Option(m, _) | DrawerRow::Action(m, _) => Some(self.modules()[m].clone()), _ => None };
        let about = module.map(|m| { let text = wrap(&self.own(&m.card.about), w.saturating_sub(6)); (m, text) }).filter(|(_, text)| lines >= text.len().max(3) + 2 + 8);
        let boxed = about.as_ref().map_or(0, |(_, text)| text.len().max(3) + 2);
        let room = if boxed > 0 { lines - boxed } else if lines > total { lines - 1 } else { lines };
        let step = if self.modules.is_none() && room >= total * 2 { 2 } else { 1 };
        let count = total.min(room / step);
        let first = (chosen + 1).saturating_sub(count);
        let value_x = x + w - FIELD - 1;
        self.layout.set = Rows { x, y: y + 1 + gap, value_x, step, first, count };
        for line in first..first+count {
            let y = y + 1 + gap + (line - first) * step;
            if rows[line]==DrawerRow::Spacer {continue;}
            if rows[line]==DrawerRow::Header { c.tag(x + 1, y, w - 2, self.tr("MODULES", "MÓDULOS"), th.accent); continue; }
            let on = line == chosen;
            let back = if on { th.selected } else { th.panel };
            if on { c.fill(x, y, w, 1, th.selected); }
            match rows[line] {
                DrawerRow::List => {
                    let value = match self.listing {
                        Listing::Idle => self.tr("Get list", "Ver lista"), Listing::Checking => self.tr("Checking...", "Consultando"),
                        Listing::Ready { .. } => self.tr("Refresh", "Actualizar"), Listing::Failed => self.tr("Retry", "Reintentar") };
                    c.text(x + 2, y, w.saturating_sub(15), self.tr("Available modules", "Módulos disponibles"), if on { th.text } else { th.muted });
                    c.text_right(x + w - 1, y, 12, value, th.accent);
                    continue;
                }
                DrawerRow::Update(m) => {
                    let version = self.modules()[m].update.as_deref().unwrap_or("");
                    c.text(x + 4, y, w - 5, &format!("{} {version}", self.tr("Update to", "Actualizar a")), th.accent);
                    continue;
                }
                DrawerRow::Action(m, a) => { c.text(x + 4, y, w - 5, &self.modules()[m].output.actions[a].label, if on { th.text } else { th.accent }); continue; }
                DrawerRow::Note(m) => { c.text(x + 4, y, w - 5, &self.modules()[m].output.note, th.muted); continue; }
                _ => {}
            }
            let s = &self.settings;
            let (label, value): (String, String) = if let DrawerRow::Setting(item) = rows[line] { let (label, value) = match item {
                Item::Lang => (self.tr("Language", "Idioma"), self.tr("English", "Español").to_string()),
                Item::Colors => (self.tr("Colors", "Colores"), if let Some(t) = self.module_theme(&self.theme) { self.own(&t.name) } else { match s.colors {
                    Colors::Night => self.tr("Night", "Noche"), Colors::Amber => self.tr("Amber", "Ámbar"),
                    Colors::Light => self.tr("Light", "Claro"), Colors::Contrast => self.tr("High contrast", "Alto contraste"), Colors::Windows => "Windows" }.into() }),
                Item::Drawing => (self.tr("Graphs", "Gráficas"), match s.drawing {
                    Drawing::Auto => self.tr("Automatic", "Automático"), Drawing::Braille => "Braille",
                    Drawing::Blocks => self.tr("Blocks", "Bloques"), Drawing::Ascii => "ASCII" }.into()),
                Item::GraphTime => (self.tr("Time shown", "Tiempo visible"), format!("{seconds:.0} s")),
                Item::Smooth => (self.tr("Motion", "Fluidez"), if s.smooth { self.tr("Always 30 fps", "Siempre 30 fps") } else { self.tr("15 fps, 30 in use", "15 fps, 30 al usar") }.into()),
                Item::Interval => (self.tr("Read processes", "Leer procesos"), format!("{} {} s", self.tr("every", "cada"), s.interval as f64 / 1000.0)),
                Item::Units => (self.tr("Units", "Unidades"), if s.units == Units::Bits { "Mbit/s" } else { "MiB/s" }.into()),
                Item::Gpu => (self.tr("Monitor GPU", "Monitorizar GPU"), if !s.gpu { self.tr("Off", "Desactivada") } else if self.card == Gpu::Missing { self.tr("Not available", "No disponible") } else { self.tr("On", "Activada") }.into()),
                Item::Font => (self.tr("Own font", "Fuente propia"), if s.font { self.tr("On", "Activada") } else { self.tr("Off", "Desactivada") }.into()),
            }; (label.into(), value) } else {
                if let DrawerRow::Option(m, o) = rows[line] {
                    let m = &self.modules()[m];
                    let option = &m.output.options[o];
                    (option.label.clone(), option.values[m.chosen.get(o).copied().unwrap_or(0).min(option.values.len() - 1)].1.clone())
                } else {
                let DrawerRow::Module(m) = rows[line] else { continue };
                let m = &self.modules()[m];
                let value = match m.status {
                    Status::Available => self.tr("Download", "Descargar").into(),
                    Status::Downloading { received, total: Some(total) } if total > 0 => {
                        let done = (received.saturating_mul(100) / total).min(100) as usize;
                        format!("[{}{}] {done}%", "#".repeat(done * 8 / 100), "-".repeat(8 - done * 8 / 100))
                    }
                    Status::Downloading { received, .. } => format!("{} KiB", received / 1024),
                    Status::Installing => self.tr("Verify / install", "Verif. / instalar").into(),
                    Status::On => self.tr("On", "Activado").into(),
                    Status::Off => self.tr("Off", "Desactivado").into(),
                    Status::Invalid => self.tr("Reinstall", "Reinstalar").into(),
                    Status::Failed => self.tr("Error / retry", "Error / reintentar").into(),
                };
                // The trash, and at the end a switch or a download. With words, where they cannot be drawn.
                let right = value_x + FIELD;
                let control = match m.status { Status::On => self.control(Control::On), Status::Off => self.control(Control::Off), Status::Available => self.control(Control::Download), _ => None };
                let label = self.own(&m.card.name) + if m.local { " (local)" } else { "" };
                c.text(x + 2, y, w - FIELD - 4, &label, if on { th.text } else { th.muted });
                let removable = self.removable(rows.get(line));
                let asking = self.removing.as_ref().is_some_and(|(id, _)| *id == m.card.id);
                let drawn = self.control(Control::Trash).is_some();
                if let Some(cells) = control {
                    let color = if m.status == Status::Off { th.muted } else { th.accent };
                    let long = cells.len();
                    for (i, ch) in cells.into_iter().enumerate() { c.put(right - long + i, y, ch, color, back); }
                } else if drawn { c.text_right(if removable { value_x + 16 } else { right }, y, 18, &value, th.text); }
                else if !asking { c.text(value_x + 2, y, if removable { 13 } else { 18 }, &value, th.text); }
                if asking {
                    let ask = self.tr("Remove?", "¿Quitar?");
                    if drawn { c.fill(value_x, y, 16, 1, back); c.text_right(value_x + 16, y, 8, ask, th.cpu[2]); } else { c.text(value_x + 2, y, 20, &format!("{ask}  {}", self.tr("X again", "X otra vez")), th.cpu[2]); }
                }
                if removable {
                    if let Some(cells) = self.control(Control::Trash) {
                        for (i, ch) in cells.into_iter().enumerate() { c.put(value_x + 17 + i, y, ch, if on || asking { th.cpu[2] } else { th.muted }, back); }
                    } else { if !asking { c.text(value_x + 15, y, 8, self.tr("X Remove", "X Quitar"), th.accent); } }
                }
                continue;
                }
            };
            c.text(x + 2, y, w - FIELD - 4, &label, if on { th.text } else { th.muted });
            let pad=18usize.saturating_sub(value.chars().count())/2;
            c.text(value_x+2+pad,y,18,&value,th.text);
            let arrows = self.control(Control::Arrows).unwrap_or(vec!['<', '>']);
            for (dx, ch) in [(0, arrows[0]), (FIELD - 1, arrows[1])] { c.put(value_x + dx, y, ch, if on { th.accent } else { th.muted }, back); }
        }
        if let Some((m, text)) = about {
            let (top, ascii) = (y + lines + 1 - boxed, self.style() == Style::Ascii);
            frame(c, (x + 1, top), (w - 2, boxed), ascii);
            c.tag(x + 3, top, w - 6, &self.with_icon(&format!("module:{}", m.card.id), &self.own(&m.card.name)), th.accent);
            if !m.card.version.is_empty() { c.text_right(x + w - 3, top, 16, &format!(" {} ", m.card.version), th.muted); }
            for (i, line) in text.iter().enumerate() { c.text(x + 3, top + 1 + i, w - 6, line, th.text); }
            return;
        }
        if room < lines {
            // What the chosen module is for, in place of the note about the file.
            if let DrawerRow::Module(m) | DrawerRow::Update(m) | DrawerRow::Option(m, _) | DrawerRow::Action(m, _) = rows[chosen.min(total - 1)] {
                let m = &self.modules()[m];
                let about = self.own(&m.card.about);
                // Of a setting, whose it is.
                let about = if matches!(rows[chosen.min(total - 1)], DrawerRow::Option(..)) { format!("{}: {about}", self.own(&m.card.name)) } else { about };
                let version = if matches!(rows[chosen.min(total - 1)], DrawerRow::Option(..)) || m.card.version.is_empty() { String::new() } else { format!("{} ", m.card.version) };
                c.text(x + 2, y + lines + gap, w - 3, &format!("{version}{about}"), th.muted);
                return;
            }
            let (note, color) = match self.storage {
                Storage::None => return,
                Storage::Saved => (self.tr("Saved in dotop.ini", "Se guarda en dotop.ini"), th.muted),
                Storage::Failed => (self.tr("Could not save dotop.ini", "No se pudo guardar dotop.ini"), th.cpu[2]),
            };
            c.text(x + 2, y + lines + gap, w - 3, note, color);
        }
    }
}

/// Text in lines of up to `width` characters, without cutting words that fit in one.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => { line.push(' '); line.push_str(word); }
            _ => lines.push(word.into()),
        }
    }
    lines
}
/// The lines of cells that share them: left, right, top and bottom of each one.
fn grid(c: &mut Canvas, cells: &[(usize, usize, usize, usize)], ascii: bool) {
    let (w, h) = (c.width, c.height);
    let th = c.theme;
    // First as directions: up 1, down 2, left 4, right 8. Together they say the character.
    let mut lines = vec![0u8; w * h];
    for &(x0, x1, y0, y1) in cells {
        for y in [y0, y1] { for x in x0..x1 { lines[y * w + x] |= 8; lines[y * w + x + 1] |= 4; } }
        for x in [x0, x1] { for y in y0..y1 { lines[y * w + x] |= 2; lines[(y + 1) * w + x] |= 1; } }
    }
    let mut characters: Vec<char> = if ascii { "   | +++ +++-+++" } else { "   │ ┘┐┤ └┌├─┴┬┼" }.chars().collect();
    if let Some([tl, tr, bl, br]) = c.corners { (characters[10], characters[6], characters[9], characters[5]) = (tl, tr, bl, br); }
    for (at, &bits) in lines.iter().enumerate() { if bits != 0 { c.put(at % w, at / w, characters[usize::from(bits)], th.line, th.panel); } }
}
/// Room for the longest name with its value.
fn fact_width(facts: &[(&str, String)]) -> usize { facts.iter().map(|(a, b)| a.chars().count() + b.chars().count() + 4).max().unwrap_or(0).max(FACT) }
/// Table of names and values inside a cell, with as many columns as needed, or as fit. The most useful facts go first.
fn draw_facts(c: &mut Canvas, (x0, x1, y0, y1): (usize, usize, usize, usize), facts: &[(&str, String)]) {
    let th = c.theme;
    let (inner, lines) = (x1 - x0 - 1, y1 - y0 - 1);
    c.fill(x0 + 1, y0 + 1, inner, lines, th.bg);
    let across = facts.len().div_ceil(lines).clamp(1, (inner / fact_width(facts)).max(1));
    let used = facts.len().div_ceil(across).min(lines);
    for line in 0..used { if line % 2 == 1 { c.fill(x0 + 1, y0 + 1 + line, inner, 1, th.panel); } }
    for (i, (name, value)) in facts.iter().enumerate().take(across * used) {
        let (from, to) = (x0 + 1 + i / used * inner / across, x0 + 1 + (i / used + 1) * inner / across);
        let y = y0 + 1 + i % used;
        c.text(from + 1, y, to - from - 2, name, th.muted);
        c.text_right(to - 1, y, to - from - 2, value, th.text);
    }
}
/// Where to put that many boxes under the graphs, so that every gap above goes on below: place and width.
fn under(boxes: usize, panels: usize, place: impl Fn(usize) -> (usize, usize)) -> Vec<(usize, usize)> {
    if boxes <= panels {
        return (0..boxes).map(|i| {
            let (first, last) = (place(i * panels / boxes), place((i + 1) * panels / boxes - 1));
            (first.0, last.0 + last.1 - first.0)
        }).collect();
    }
    (0..panels).flat_map(|p| {
        let (x, w) = place(p);
        let count = boxes / panels + usize::from(p < boxes % panels);
        let each = (w + 1) / count;
        (0..count).map(move |i| (x + i * each, if i + 1 == count { w - i * each } else { each - 1 })).collect::<Vec<_>>()
    }).collect()
}
/// From this number of levels, a chart is a line and not separate bars.
const CHART_LINE: usize = 32;
/// Narrowest column of the table of facts.
const FACT: usize = 27;
/// How the CPU view shares its space: a grid of equal cells, and the table in the ones left over or in a strip below.
struct CpuPlan { cols: usize, rows: usize, height: usize, strip: usize, beside: bool }
fn cpu_plan(total: usize, facts: usize, w: usize, h: usize) -> CpuPlan {
    const MIN: (usize, usize) = (13, 4);
    let most = ((w - 1) / MIN.0).max(1);
    let strip = facts.div_ceil((w / FACT).max(1)) + 1;
    // In a low window there is only room for the processors.
    let strip = if h >= strip + 1 + MIN.1 * 2 { strip } else { 0 };
    let plan = |cols: usize| {
        let rows = total.div_ceil(cols);
        let left = cols * rows - total;
        let (cell_w, cell_h) = ((w - 1) / cols, (h - 1) / rows);
        let beside = left > 0 && cell_h > 1 && facts.div_ceil(cell_h - 1) * FACT < left * cell_w;
        let (height, strip) = if beside { (h, 0) } else { (h - strip, strip) };
        // A character is about twice as tall as wide.
        let shape = (w as f64 / cols as f64) / (height as f64 / rows as f64 * 2.0);
        // Blank cells are the worst. The table needs one or two, not a whole row.
        let waste = if beside { (left - 1) as f64 * 0.2 } else { 0.1 + left as f64 };
        (CpuPlan { cols, rows, height, strip, beside }, waste + (shape / 1.7).ln().abs())
    };
    (1..=most.min(total)).map(plan).filter(|(p, _)| (p.height - 1) / p.rows >= MIN.1).min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(CpuPlan { cols: most, rows: ((h - strip - 1) / MIN.1).max(1), height: h - strip, strip, beside: false }, |(p, _)| p)
}
/// Blank line under the title and over the keys. Low windows need those lines for the list.
fn gap(h: usize) -> usize { usize::from(h >= 20) }
/// First line under the graphs.
fn under_panels(h: usize) -> usize { 1 + gap(h) + panel_height(h) }
fn panel_height(h: usize) -> usize { if h >= 18 { (h * 2 / 5).clamp(6, 20) } else { 3 } }
fn push(q: &mut VecDeque<(Instant, f64)>, now: Instant, v: f64) {
    if q.len() == HISTORY { q.pop_front(); }
    q.push_back((now, v));
}

/// Value at an instant, with a smooth transition between the two nearest samples.
fn value_at(q: &VecDeque<(Instant, f64)>, t: Instant) -> Option<f64> {
    let i = q.partition_point(|s| s.0 <= t);
    if i == 0 { return None; }
    let (t0, v0) = q[i - 1];
    let Some(&(t1, v1)) = q.get(i) else { return Some(v0) };
    let k = (t - t0).as_secs_f64() / (t1 - t0).as_secs_f64().max(1e-6);
    Some(v0 + (v1 - v0) * k * k * (3.0 - 2.0 * k))
}
fn gpu_of(card: &Gpu, pid: u32) -> f64 { if let Gpu::Ready(s) = card { s.processes.get(&pid).copied().unwrap_or(0.0) } else { 0.0 } }
fn percent(memory: Option<(u64, u64)>) -> Option<f64> {
    memory.map(|(used, total)| 100.0 * used as f64 / total.max(1) as f64)
}
fn visible_peak(q: &VecDeque<(Instant, f64)>, now: Instant, seconds: f64) -> f64 {
    let from = now.checked_sub(Duration::from_secs_f64(seconds));
    q.iter().rev().take_while(|s| from.is_none_or(|f| s.0 >= f)).map(|s| s.1).fold(0.0, f64::max)
}

#[derive(Clone, Copy)]
struct Plot { style: Style, clock: Instant, epoch: Instant, dot: f64, delay: f64 }
impl Plot {
    /// Instant for a column of dots, counting from the right.
    fn time(&self, dots_back: usize) -> Option<Instant> {
        let mut t = self.clock.saturating_duration_since(self.epoch).as_secs_f64();
        // Moves by whole dots: the shape does not shimmer and the console repaints less.
        t = (t / self.dot).floor() * self.dot;
        let t = t - self.delay - dots_back as f64 * self.dot;
        if t >= 0.0 { Some(self.epoch + Duration::from_secs_f64(t)) } else { None }
    }
}

/// Empty box with its border.
fn frame(c: &mut Canvas, (x, y): (usize, usize), (w, h): (usize, usize), ascii: bool) {
    let th = c.theme;
    let ([tl, tr, bl, br], [across, down]) = if ascii { (['+'; 4], ['-', '|']) } else { (c.corners.unwrap_or(['┌', '┐', '└', '┘']), ['─', '│']) };
    c.fill(x, y, w, h, th.panel);
    for i in 1..w - 1 { c.put(x + i, y, across, th.line, th.panel); c.put(x + i, y + h - 1, across, th.line, th.panel); }
    for j in 1..h - 1 { c.put(x, y + j, down, th.line, th.panel); c.put(x + w - 1, y + j, down, th.line, th.panel); }
    for (cx, cy, ch) in [(x, y, tl), (x + w - 1, y, tr), (x, y + h - 1, bl), (x + w - 1, y + h - 1, br)] { c.put(cx, cy, ch, th.line, th.panel); }
}
/// Bar that advances by fractions of a cell: the last one blends with the background. In braille, by columns of dots.
fn draw_bar(c: &mut Canvas, x: usize, y: usize, w: usize, level: f64, color: impl Fn(f64) -> Rgb, bg: Rgb, style: Style) {
    let th = c.theme;
    let filled = level.clamp(0.0, 1.0) * w as f64;
    for i in 0..w {
        let part = (filled - i as f64).clamp(0.0, 1.0);
        let on = color(i as f64 / w.max(1) as f64);
        if style == Style::Fine {
            // Two columns of dots per cell, like the graphs.
            let ch = [' ', '⡇', '⣿'][(part * 2.0).round() as usize];
            c.put(x + i, y, ch, on, mix(bg, th.line, 0.35));
        } else if style == Style::Ascii {
            let ch = if part >= 0.75 { '#' } else if part >= 0.25 { '=' } else { '.' };
            c.put(x + i, y, ch, if part >= 0.25 { on } else { th.line }, bg);
        } else {
            c.put(x + i, y, ' ', th.text, mix(mix(bg, th.line, 0.35), on, part * 0.85));
        }
    }
}

/// A value ready to draw: its characters, the columns they take, the blank ones before and between, and the lines.
struct Large { glow: u8, glyphs: Vec<Glyph>, width: usize, lead: usize, gap: usize, rows: usize }
struct Panel<'a> { x: usize, y: usize, w: usize, h: usize, title: &'a str, large: Option<Large>, value: String, note: String, level: f64, ceiling: f64, colors: &'a [Rgb; 3] }
impl Panel<'_> {
    fn draw(&self, c: &mut Canvas, history: &VecDeque<(Instant, f64)>, plot: Plot) {
        let th = c.theme;
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let ascii = plot.style == Style::Ascii;
        frame(c, (x, y), (w, h), ascii);
        // As a label, it takes the color of its graph.
        let label = c.label.is_some();
        c.tag(x + 2, y, w.saturating_sub(4), self.title, if label { mix(self.colors[0], th.text, 0.15) } else { th.muted });
        let value_x = 4 + self.title.chars().count() + usize::from(label);
        let color = ramp(self.colors, self.level / 100.0);
        if label { c.text(x + value_x - 1, y, 1, " ", th.text); }
        // It is not repeated when it is also large.
        let value = if self.large.is_some() { "" } else { &self.value };
        if !value.is_empty() { c.text(x+value_x,y,w.saturating_sub(value_x+1),&format!("{value} "),mix(th.text,color,0.7)); }
        // The note is left out when it does not fit whole.
        let (used, need) = (value_x+value.chars().count()+1,self.note.chars().count()+2);
        if need > 2 && used + need + 2 <= w { c.text_right(x + w - 2, y, need, &format!(" {} ", self.note), th.muted); }
        draw_bar(c, x + 2, y + h - 2, w - 4, self.level / 100.0, |t| ramp(self.colors, t), th.panel, plot.style);
        let rows = h - 3;
        if plot.style == Style::Fine { self.draw_fine(c, history, plot, rows); } else { self.draw_blocks(c, history, plot, rows); }
        if let Some(large) = &self.large {
            self.draw_large(c, large, color, plot.style);
            if large.glow > 0 { self.draw_glow(c, large); }
        }
    }
    /// Light behind a large value, over all that has the background of the panel. It comes from the place of the value and not
    /// from its lines, and its color goes in steps: that way it is sent only when it can be seen to change.
    fn draw_glow(&self, c: &mut Canvas, large: &Large) {
        const REACH: usize = 7;
        // Light that arrives at `at` from the places between `from` and `to`, up to 1.
        let light = |at: f64, from: usize, to: usize| (from..to).map(|i| (-(i as f64 + 0.5 - at).powi(2) / 9.0).exp()).sum::<f64>() / 5.32;
        let tall = large.glyphs.iter().map(Glyph::height).max().unwrap_or(0);
        let wide: usize = large.glyphs.iter().map(|g| g.width + large.gap).sum();
        // In columns, and in halves of a line, which are as high as a column is wide.
        let (left, bottom) = (self.x + 2 + large.lead, self.y + 1 + large.rows);
        let (right, top) = (left + wide, bottom - tall);
        let (panel, level) = (Canvas::near(c.theme.panel), (self.level / 4.0).round() * 4.0);
        let color = mix(c.theme.text, ramp(self.colors, level / 100.0), 0.85);
        let across: Vec<f64> = (0..c.width).map(|x| light(x as f64 + 0.5, left, right)).collect();
        for y in top.saturating_sub(REACH / 2).max(self.y)..(bottom + REACH / 2).min(self.y + self.h - 2) {
            let [up, down] = [0, 1].map(|half| light((y * 2 + half) as f64 + 0.5, top * 2, bottom * 2) * 0.42 * f64::from(large.glow) / 100.0);
            for x in left.saturating_sub(REACH).max(self.x)..(right + REACH).min(self.x + self.w) {
                let cell = &mut c.cells[y * c.width + x];
                // What could not be told from the panel is not sent, and what goes before it ends without a step.
                let [up, down] = [up, down].map(|k| (k * across[x] - 0.018).max(0.0));
                if cell.bg != panel || up.max(down) < 0.004 { continue; }
                let [up, down] = [up, down].map(|k| mix(c.theme.panel, color, k));
                if cell.ch != ' ' { cell.bg = mix(up, down, 0.5); } else if up == down { cell.bg = down; } else { *cell = Cell { ch: '\u{2580}', fg: up, bg: down }; }
            }
        }
    }
    /// A division of the panel in its top left corner, over the oldest part of the graph. It shares the border.
    fn draw_large(&self, c: &mut Canvas, large: &Large, color: Rgb, style: Style) {
        let th = c.theme;
        let (left, top, right, bottom) = (self.x + 2, self.y + 1, self.x + 2 + large.width, self.y + 1 + large.rows);
        c.fill(left, top, large.width, large.rows, th.panel);
        let [across, down, start, end, join] = if style == Style::Ascii { ['-', '|', '+', '+', '+'] } else { ['─', '│', '├', '┘', '┬'] };
        let end = c.corners.map_or(end, |all| all[3]);
        for x in self.x + 1..right { c.put(x, bottom, across, th.line, th.panel); }
        for y in top..bottom { c.put(right, y, down, th.line, th.panel); }
        c.put(self.x, bottom, start, th.line, th.panel);
        c.put(right, bottom, end, th.line, th.panel);
        // The note of the panel may be on that place of the border.
        if c.cells[self.y * c.width + right].ch == across { c.put(right, self.y, join, th.line, th.panel); }
        let tall = large.rows * 2;
        // Lighter at the top, always readable on the background.
        let shade = |dot: usize| mix(th.text, color, 0.5 + 0.35 * dot as f64 / tall as f64);
        let mut at = left + large.lead;
        let square = large.glyphs.iter().any(|g| !g.rows.is_empty());
        for Glyph { width, rows, text } in &large.glyphs {
            for (row, line) in text.iter().enumerate() {
                for (column, ch) in line.iter().enumerate() {
                    // Next to square dots, which have a margin below, ordinary text goes one line higher.
                    let y = large.rows - text.len() + row - usize::from(square);
                    c.put(at + column, top + y, *ch, if large.gap == 0 { shade(tall / 2) } else { shade(y * 2) }, th.panel);
                }
            }
            if !text.is_empty() { at += width + large.gap; continue; }
            // Aligned at the bottom, so a point stays on the line.
            let lit = |dot: usize, column: usize| (dot + rows.len() + 1).checked_sub(tall).and_then(|r| rows.get(r)).is_some_and(|r| r >> (width - 1 - column) & 1 == 1);
            // Four braille dots for each one, without the outer corners and with the steps of the diagonals filled.
            let near = |dot: usize, column: usize, down: isize, right: isize| match (dot.checked_add_signed(down), column.checked_add_signed(right)) {
                (Some(d), Some(x)) if d < tall && x < *width => lit(d, x),
                _ => false,
            };
            let braille = |dot: usize, column: usize| {
                let (down, right) = (if dot % 2 == 0 { -1 } else { 1 }, if column % 2 == 0 { -1 } else { 1 });
                let (dot, column) = (dot / 2, column / 2);
                let (outside, inside) = (near(dot, column, down, 0) as u8 + near(dot, column, 0, right) as u8, near(dot, column, -down, 0) && near(dot, column, 0, -right));
                if near(dot, column, 0, 0) { !(outside == 0 && inside) } else { outside == 2 && !near(dot, column, down, right) }
            };
            for row in 0..large.rows {
                for column in 0..*width {
                    if style != Style::Fine {
                        let (up, down) = (row * 2, row * 2 + 1);
                        match (lit(up, column), lit(down, column)) {
                            (false, false) => {}
                            (true, true) => c.put(at + column, top + row, '▀', shade(up), shade(down)),
                            (true, false) => c.put(at + column, top + row, '▀', shade(up), th.panel),
                            (false, true) => c.put(at + column, top + row, '▄', shade(down), th.panel),
                        }
                        continue;
                    }
                    let mut bits = 0;
                    for (side, dots) in DOTS.iter().enumerate() {
                        for (k, bit) in dots.iter().rev().enumerate() { if braille(row * 4 + k, column * 2 + side) { bits |= bit; } }
                    }
                    // The window has no room in memory for the corners: two sizes of dots together look worse than square ones.
                    if c.memory { bits = if lit(row * 2, column) { UPPER } else { 0 } | if lit(row * 2 + 1, column) { 0xff & !UPPER } else { 0 }; }
                    if bits != 0 { c.put(at + column, top + row, char::from_u32(0x2800 + bits).unwrap_or(' '), shade(row * 2 + 1), th.panel); }
                }
            }
            at += width + 1;
        }
    }
    fn draw_blocks(&self, c: &mut Canvas, history: &VecDeque<(Instant, f64)>, plot: Plot, rows: usize) {
        let th = c.theme;
        let (x, y, w) = (self.x, self.y, self.w);
        let ascii = plot.style == Style::Ascii;
        let height = (rows * 2) as f64;
        for i in 0..w - 4 {
            let Some(v) = plot.time((w - 5 - i) * 2).and_then(|t| value_at(history, t)) else { continue };
            let top = (v / self.ceiling).clamp(0.0, 1.0) * height;
            let pixel = |from_bottom: usize| {
                let p = from_bottom as f64;
                let cover = (top - p).clamp(0.0, 1.0);
                // Bright top edge. The fill depends only on height, so it is not sent again at each step.
                let glow = 0.3 + 0.35 * p / height;
                let edge = glow + (1.0 - glow) * (2.0 - (top - p)).clamp(0.0, 1.0);
                (cover, mix(th.panel, ramp(self.colors, (p + 1.0) / height * self.ceiling / 100.0), cover * edge))
            };
            for j in 0..rows {
                let base = (rows - 1 - j) * 2;
                let ((low, low_color), (high, high_color)) = (pixel(base), pixel(base + 1));
                if ascii {
                    let ramp_chars = [' ', '.', ':', '=', '#'];
                    let k = ((low + high) * 2.0).round() as usize;
                    c.put(x + 2 + i, y + 1 + j, ramp_chars[k], ramp(self.colors, (base as f64 + 1.0) / height * self.ceiling / 100.0), th.panel);
                } else {
                    // Half a cell per pixel: text color on top, background color below.
                    if low + high == 0.0 { continue; }
                    c.put(x + 2 + i, y + 1 + j, '▀', high_color, low_color);
                }
            }
        }
    }
}

impl Panel<'_> {
    /// Filled area in braille: each cell provides 2 columns and 4 heights.
    fn draw_fine(&self, c: &mut Canvas, history: &VecDeque<(Instant, f64)>, plot: Plot, rows: usize) {
        let th = c.theme;
        // Bits of each column of dots, from bottom to top.
        let height = rows * 4;
        let columns = self.w - 4;
        for i in 0..columns {
            let level = |side: usize| plot.time((columns - 1 - i) * 2 + 1 - side).and_then(|t| value_at(history, t))
                .map_or(0, |v| ((v / self.ceiling).clamp(0.0, 1.0) * height as f64).round().max(1.0) as usize);
            let levels = [level(0), level(1)];
            for j in 0..rows {
                let base = (rows - 1 - j) * 4;
                let mut bits = 0;
                for (side, &n) in levels.iter().enumerate() {
                    for (k, bit) in DOTS[side].iter().enumerate() { if base + k < n { bits |= bit; } }
                }
                if bits == 0 { continue; }
                let color = ramp(self.colors, (base as f64 + 2.0) / height as f64 * self.ceiling / 100.0);
                // The edge is bright. The fill depends only on height, so it is not sent again as the graph moves.
                let full = bits == 0xff;
                let light = if full { 0.45 + 0.35 * base as f64 / height as f64 } else { 1.0 };
                let bg = if full { mix(th.panel, color, light * 0.1) } else { th.panel };
                c.put(self.x + 2 + i, self.y + 1 + j, char::from_u32(0x2800 + bits).unwrap_or(' '), mix(th.panel, color, light), bg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProcessRow;
    fn snapshot(seq: u64, cpu: f64, rows: &[(u32, Option<f64>, u64)]) -> Snapshot {
        Snapshot { sequence: seq, sample_ms: 3.0, cpu: Some(cpu), memory: Some((4 << 30, 16 << 30)), truncated: false, enumeration_ok: true,
            rows: rows.iter().map(|&(pid, cpu, ram)| ProcessRow { pid, name: format!("p{pid}.exe"), ram: Some(ram << 20), cpu, cpu_readable: cpu.is_some() }).collect() }
    }
    fn pids(a: &App) -> Vec<u32> { a.rows.iter().map(|r| r.pid).collect() }
    fn after(t: Instant, ms: u64) -> Instant { t + Duration::from_millis(ms) }

    #[test] fn orders_and_keeps_missing_last() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true);
        a.ingest(snapshot(1, 5.0, &[(1, Some(2.0), 9), (2, None, 50), (3, Some(8.0), 1), (0, Some(90.0), 0)]), t);
        assert_eq!(pids(&a), [3, 1, 2]);
        a.handle(Input::Char('c'), t); assert_eq!(pids(&a), [1, 3, 2]);
        a.handle(Input::Char('m'), t); assert_eq!(pids(&a), [2, 1, 3]);
    }
    fn gpu(total: f64, processes: &[(u32, f64)]) -> Option<GpuSample> {
        Some(GpuSample { total: Some(total), memory: Some((1 << 30, 8 << 30)), processes: processes.iter().copied().collect() })
    }
    fn screen(c: &Canvas) -> String { c.cells.chunks(c.width).map(|r| r.iter().map(|x| x.ch).chain(['\n']).collect::<String>()).collect() }
    #[test] fn gpu_sorts_and_disappears_without_a_card() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 30);
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1), (3, Some(1.0), 1)]), t);
        a.ingest_gpu(gpu(70.0, &[(2, 60.0), (3, 10.0)]), t);
        a.handle(Input::Char('g'), t); assert_eq!(pids(&a), [2, 3, 1]);
        // New rows keep the last known use until the next reading.
        a.ingest(snapshot(2, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1), (3, Some(1.0), 1)]), after(t, 1000));
        assert_eq!(pids(&a), [2, 3, 1]);
        for ms in 0..30 { a.draw(&mut c, after(t, 1000 + ms * 100)); }
        let text = screen(&c);
        assert!(text.contains("GPU 70.0%") && text.contains("1.0 of 8.0 GiB") && text.contains("GPU ▼"), "{text}");
        a.ingest_gpu(None, after(t, 5000));
        assert_eq!(pids(&a), [1, 2, 3]);
        a.draw(&mut c, after(t, 5000));
        assert!(!screen(&c).contains("GPU"));
        a.handle(Input::Char('g'), after(t, 5000)); assert_eq!(pids(&a), [1, 2, 3]);
    }
    #[test] fn windows_theme_keeps_three_distinct_resource_palettes() {
        let t = Instant::now(); let mut a = App::new(Settings { colors: Colors::Windows, ..Settings::default() }, true);
        let mut c = Canvas::new(120, 30); a.handle(Input::Char('s'), t); a.draw(&mut c, t);
        assert_eq!(c.theme.bg, WINDOWS.bg);
        assert!(screen(&c).contains("Windows"));
        for i in 0..3 {
            assert!(WINDOWS.cpu[i].2 > WINDOWS.cpu[i].1 && WINDOWS.cpu[i].1 > WINDOWS.cpu[i].0);
            assert!(WINDOWS.ram[i].2 > WINDOWS.ram[i].1 && WINDOWS.ram[i].1 < WINDOWS.cpu[i].1);
            assert!(WINDOWS.gpu[i].2 > WINDOWS.gpu[i].0 && WINDOWS.gpu[i].0 > WINDOWS.gpu[i].1);
        }
    }
    fn module(id: &str, status: Status, lines: &[&str]) -> View {
        let mut output = crate::module_api::Output::default();
        for line in lines { assert!(output.read(line), "{line}"); }
        let name = |s: &str| format!("{}{s}", id.to_uppercase());
        View { card: crate::module_api::Card { id: id.into(), version: "1.0.0".into(), name: [name(""), name("-es")], about: [format!("About {id}"), String::new()] }, status, local: false, update: None, chosen: vec![0; output.options.len()], output }
    }
    #[test] fn any_module_can_be_installed_used_and_removed() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 34);
        a.set_modules(vec![module("alpha", Status::Available, &[]), module("beta", Status::On, &["action fix Fix it", "note All right"])], t);
        a.handle(Input::Char('s'), t);
        for _ in 0..ITEMS.len() { a.handle(Input::Down, t); }
        let row = |a: &App| a.drawer_rows()[a.editing.unwrap()];
        assert_eq!(row(&a), DrawerRow::Module(0));
        a.handle(Input::Enter, t); assert_eq!(a.take_requests(), [Request::Toggle("alpha".into())]);
        a.handle(Input::Delete, t); assert!(a.take_requests().is_empty(), "nothing to remove yet");
        a.draw(&mut c, t); assert!(screen(&c).contains("Download") && screen(&c).contains("1.0.0 ─") && screen(&c).contains("│ About alpha"));
        a.set_modules(vec![module("alpha", Status::Downloading { received: 60, total: Some(100) }, &[]), module("beta", Status::On, &["action fix Fix it", "note All right"])], t);
        a.draw(&mut c, t); assert!(screen(&c).contains("60%"));
        a.handle(Input::Enter, t); assert!(a.take_requests().is_empty(), "busy");
        a.handle(Input::Down, t); assert_eq!(row(&a), DrawerRow::Module(1));
        a.handle(Input::Char('x'), t); assert!(a.take_requests().is_empty(), "it asks first");
        a.handle(Input::Char('x'), t); assert_eq!(a.take_requests(), [Request::Remove("beta".into())]);
        a.handle(Input::Down, t); a.handle(Input::Enter, t);
        assert_eq!(a.take_requests(), [Request::Act("beta".into(), "fix".into())]);
        // Another module appears before it: the same row is still chosen.
        let mut beta = module("beta", Status::On, &["action more More", "action fix Fix it"]); beta.update = Some("1.2.0".into());
        a.set_modules(vec![module("aaa", Status::Available, &[]), module("alpha", Status::Off, &[]), beta], t);
        assert_eq!(row(&a), DrawerRow::Action(2, 1));
        a.handle(Input::Up, t); a.handle(Input::Up, t); a.handle(Input::Enter, t);
        assert_eq!(a.take_requests(), [Request::Update("beta".into())]);
        a.draw(&mut c, t); assert!(screen(&c).contains("Update to 1.2.0"));
        for _ in 0..5 { a.handle(Input::Down, t); }
        assert_eq!(row(&a), DrawerRow::List);
        a.handle(Input::Char(' '), t); assert_eq!(a.take_requests(), [Request::List]); assert!(a.paused.is_none());
        a.set_modules(vec![], t); assert_eq!(row(&a), DrawerRow::List);
        a.draw(&mut Canvas::new(MIN_WIDTH, MIN_HEIGHT), t);
    }
    #[test] fn a_module_can_add_a_large_graph_like_the_ones_of_the_program() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 30);
        a.ingest_gpu(gpu(40.0, &[]), t);
        for s in 0..20 {
            let level = 40 + s;
            a.set_modules(vec![module("npu", Status::On, &["data 0 Memory|1.0 GiB", &format!("graph 0 NPU|{level}%|{level}|1.0 GiB|7ad1c4")])], after(t, s * 1000));
            a.draw(&mut c, after(t, s * 1000 + 500));
        }
        let text = screen(&c);
        let top = text.lines().nth(2).unwrap();
        assert!(["CPU", "GPU", "RAM", "NPU 59%"].iter().all(|p| top.contains(p)), "{text}");
        let right: String = text.lines().skip(3).take(10).map(|l| l.chars().skip(92).collect::<String>()).collect();
        assert!(right.contains(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch)), "its graph is drawn: {text}");
        assert!(text.contains("Memory 1.0 GiB"));
        // Without room for a fourth graph, it is one more value.
        let mut narrow = Canvas::new(70, 30); a.draw(&mut narrow, after(t, 20_000));
        let text = screen(&narrow);
        assert!(!text.lines().nth(2).unwrap().contains("NPU") && text.lines().any(|l| l.contains("│ NPU")), "{text}");
        for (w, h) in [(56, 12), (90, 18), (300, 60)] { a.draw(&mut Canvas::new(w, h), after(t, 21_000)); }
        a.set_modules(vec![module("npu", Status::Off, &[])], after(t, 22_000)); a.draw(&mut c, after(t, 22_000));
        assert!(!screen(&c).lines().take(14).any(|l| l.contains("NPU")) && a.graphs.is_empty());
    }
    #[test] fn titles_and_keys_are_labels_where_they_can_be_drawn() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(140, 36);
        let view = module("cell", Status::On, &["data 0 A|1", "card 0 State|x|y", "chart 0 Day|80%|100%,0%|a,b|20,40"]);
        a.set_modules(vec![view.clone()], t); a.draw(&mut c, t); let plain = screen(&c);
        // Without any module: it is ours. A module can change the ends.
        a.look = Look::Shapes; a.draw(&mut c, t); let ours = screen(&c);
        a.set_modules(vec![view.clone(), module("look", Status::On, &["label ▶ ◀ →"])], t); a.draw(&mut c, t); assert!(screen(&c).contains("▶CPU◀"));
        a.set_modules(vec![view], t); a.draw(&mut c, t); assert_eq!(screen(&c), ours);
        let text = screen(&c);
        let square = |text: &str| text.contains(['┌', '┐', '└', '┘']);
        assert!(!square(&text) && ['╭', '╮', '╰', '╯'].iter().all(|ch| text.matches(*ch).count() >= 4), "{text}");
        assert!(["\u{e0b6}dotop\u{e0b0} read-only\u{e0b4}", "\u{e0b6}CPU\u{e0b4}", "\u{e0b6}S\u{e0b0}settings\u{e0b4}"].iter().all(|p| text.contains(p)), "{text}");
        // The click on the key of the settings is where it is drawn.
        let (x0, x1, y) = a.layout.settings_toggle.unwrap();
        assert_eq!(text.lines().nth(y).unwrap().chars().skip(x0).take(x1 - x0).collect::<String>(), "\u{e0b6}S\u{e0b0}settings\u{e0b4}");
        a.handle(Input::Char('1'), t); a.draw(&mut c, t); let text = screen(&c);
        assert!(!square(&text) && ['╭', '╮', '╰', '╯'].iter().all(|ch| text.matches(*ch).count() == 1), "{text}");
        assert!(["dotop\u{e0b0}  CELL\u{e0b4}", "\u{e0b6}STATE\u{e0b4}", "\u{e0b6}DAY\u{e0b4} 80% ", "\u{e0b6}Esc\u{e0b0}back\u{e0b4} \u{e0b6}Space\u{e0b0}pause\u{e0b4}"].iter().all(|p| text.contains(p)), "{text}");
        a.settings.drawing = Drawing::Ascii; a.draw(&mut c, t); assert!(screen(&c).is_ascii());
        a.settings.drawing = Drawing::Auto; a.handle(Input::Escape, t);
        a.set_modules(vec![module("cell", Status::On, &["data 0 A|1", "card 0 State|x|y", "chart 0 Day|80%|100%,0%|a,b|20,40"])], t); a.look = Look::Plain; a.draw(&mut c, t);
        assert_eq!(screen(&c), plain);
    }
    #[test] fn only_what_the_window_can_draw_is_used() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 34);
        for ms in (0..3000).step_by(100) { a.sample(Some(60.0), Some((8 << 30, 16 << 30)), after(t, ms)); a.draw(&mut c, after(t, ms)); }
        a.set_modules(vec![module("look", Status::On, &["data 0 A|1", "symbol \u{e908}", "icon ram ★"])], t);
        let private = |c: char| ('\u{e000}'..='\u{f8ff}').contains(&c);
        let mut shown = |look| { a.set_look(look, false); c.sent.clear(); a.draw(&mut c, after(t, 3000)); let mut sent = String::new(); c.flush(&mut sent); (screen(&c), sent) };
        // Nothing that could be seen as an empty box. What is ordinary text stays.
        let (text, _) = shown(Look::Plain); assert!(!text.contains(private) && text.contains("★ RAM") && text.contains('┌'), "{text}");
        let (text, sent) = shown(Look::Shapes); assert!(text.contains("\u{e0b6}CPU\u{e0b4}") && text.contains('╭') && !text.contains('\u{e900}') && sent.contains('\u{28ff}'), "{text}");
        let (text, sent) = shown(Look::Own); assert!(text.contains("\u{e900} CPU") && sent.contains('\u{28ff}'));
        let (text, sent) = shown(Look::Memory); // the icon in two halves, and the bars and graphs with ours
        assert!(text.contains("\u{ef38}\u{ef39}CPU") && text.contains("\u{ef48}\u{ef49}LOOK") && !sent.contains('\u{28ff}') && sent.contains('\u{ef37}') && !text.contains(|c| ('\u{e900}'..='\u{ef1f}').contains(&c)), "{text}");
        assert_eq!((filled(0xff), filled(0x40), filled(0xc0), filled(0x80), filled(0x01), filled(0)), (Some(23), Some(4 + 1 - 1 + 1 - 1), Some(5), Some(0), None, None));
        assert_eq!((filled(UPPER), filled(0xff & !UPPER)), (Some(94), Some(11)));
        let (text, sent) = shown(Look::Symbols); assert!(text.contains("\u{e900} CPU") && !sent.contains(|c| ('\u{2800}'..='\u{28ff}').contains(&c)) && sent.contains('\u{ecff}'));
    }
    #[test] fn our_icons_are_in_the_font_and_only_once() {
        let mut names: Vec<_> = PROGRAMS.iter().flat_map(|p| p.1.split(' ')).collect();
        let total = names.len(); names.sort_unstable(); names.dedup(); assert_eq!(names.len(), total);
        assert!(PROGRAMS.iter().map(|p| p.0).chain(PARTS.iter().map(|p| p.1)).all(|c| ICONS.contains(&c)));
        assert_eq!((own_icon("exe:chrome.exe"), own_icon("exe:system").is_some(), own_icon("exe:x.exe"), own_icon("module:disk")), (Some('\u{e90b}'), true, None, None));
    }
    #[test] fn a_module_can_bring_its_own_icons() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 80);
        // 60 drawings, each one for a program: more than fit in the window at once.
        let art = |i: usize| format!("{:03x}{}", i + 1, "000".repeat(11));
        let mut lines: Vec<String> = (0..60).map(|i| format!("drawing d{i} {}", art(i))).chain((0..60).map(|i| format!("icon exe:p{}.exe @d{i}", i + 1))).collect();
        lines.extend(["drawing own 800".to_string() + &"000".repeat(11), "symbol @own".into(), "data 0 A|1".into()]);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        a.set_modules(vec![module("cats", Status::On, &lines)], t);
        let rows = |from: u32, n: u32| (from..from + n).map(|pid| (pid, Some(f64::from(500 - pid) / 10.0), 1)).collect::<Vec<_>>();
        let mut frame = |a: &mut App, look, keeps, from, n| {
            a.set_look(look, keeps); a.ingest(snapshot(1, 5.0, &rows(from, n)), t); c.sent.clear();
            let mut sent = String::new(); a.draw(&mut c, after(t, 100)); c.flush(&mut sent); (screen(&c), sent)
        };
        let codes = |text: &str| { let mut all: Vec<char> = text.lines().filter_map(|l| l.chars().nth(2).filter(|c| ('\u{ef20}'..='\u{ef7f}').contains(c))).collect(); all.sort_unstable(); all.dedup(); all.len() };
        for (look, room) in [(Look::Memory, 35), (Look::Own, 48), (Look::Symbols, 48)] {
            // 20 at once, all different, each one sent once, and none of our codes.
            let (text, sent) = frame(&mut a, look, true, 1, 20);
            assert_eq!((codes(&text), sent.matches("\x1bP1;").count()), (20, 21), "{look:?} {text}");
            assert!(sent.find("\x1bP1;").unwrap() < sent.find("\x1b[?2026h").unwrap() && !text.contains(|c| (FIRST_DRAWING..=LAST_DRAWING).contains(&c)), "{text}");
            // Nothing new on the screen: nothing is sent again.
            let mut again = String::new(); let mut same = Canvas::new(120, 80); a.draw(&mut same, after(t, 200)); same.flush(&mut again); assert!(!again.contains("\x1bP1;"));
            // Too many: those that do not fit have no icon, and nothing strange.
            let (text, _) = frame(&mut a, look, true, 1, 60);
            assert!(codes(&text) <= room && codes(&text) >= room - 5 && !text.contains(|c| (FIRST_DRAWING..=LAST_DRAWING).contains(&c)), "{look:?} {}", codes(&text));
        }
        // Scrolling through all of them, the places are used again.
        a.set_look(Look::Memory, true); let mut seen = 0; let mut c2 = Canvas::new(120, 80);
        for from in (1..=41).step_by(10) { for i in 0..6 { a.ingest(snapshot(1, 5.0, &rows(from, 20)), t); let mut out = String::new(); a.draw(&mut c2, after(t, 300 + i)); c2.flush(&mut out); seen += out.matches("\x1bP1;").count(); } assert_eq!(codes(&screen(&c2)), 20, "{from}"); }
        assert!(seen >= 60, "{seen}");
        // A window that keeps nothing shows ours.
        let (text, sent) = frame(&mut a, Look::Own, false, 1, 20);
        assert!(!sent.contains("\x1bP1;") && text.contains("\u{e903} p1.exe"), "{text}");
        assert!(!frame(&mut a, Look::Plain, false, 1, 20).0.contains(|c| c >= '\u{e000}'));
    }
    #[test] fn the_whole_description_of_a_module_is_shown() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true);
        let long = "One more column in the list: read and written, GPU memory, NPU, connections, threads or handles";
        let mut m = module("column", Status::On, &["option what What|a=A|b=B"]); m.card.about = [long.into(), String::new()];
        a.set_modules(vec![m], t); a.handle(Input::Char('s'), t); for _ in 0..ITEMS.len() { a.handle(Input::Down, t); }
        assert!(wrap(long, 40).iter().all(|l| l.chars().count() <= 40) && wrap(long, 40).join(" ") == long && wrap("", 9).is_empty());
        // Also with one of its settings, in any style and any width, and never over the list.
        for (w, h) in [(120, 34), (56, 40), (300, 60)] { for d in [Drawing::Auto, Drawing::Ascii] {
            a.settings.drawing = d; let mut c = Canvas::new(w, h); a.draw(&mut c, t); let text = screen(&c);
            assert!(long.split(' ').all(|word| text.contains(word)) && text.contains("COLUMN"), "{w}x{h} {text}");
        } }
        // In a low window, one line, so there is room for the list.
        a.settings.drawing = Drawing::Auto; let mut c = Canvas::new(120, 14); a.draw(&mut c, t); assert!(!screen(&c).contains("handles"));
    }
    #[test] fn modules_have_a_switch_a_download_and_a_trash() {
        assert!(CONTROLS.lines().count() == 12 && CONTROLS.lines().all(|l| l.len() == 128) && controls().iter().all(|t| t.2.iter().any(|row| *row != 0)));
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); a.set_look(Look::Memory, true);
        a.set_modules(vec![module("alpha", Status::On, &[]), module("beta", Status::Off, &[]), module("gamma", Status::Available, &[]), module("delta", Status::Invalid, &[])], t);
        a.handle(Input::Char('s'), t); let mut c = Canvas::new(120, 40); a.draw(&mut c, t);
        let code = |c: &char| ('\u{ef20}'..='\u{ef7f}').contains(c);
        let row = |c: &Canvas, name: &str| { let y = (0..40).find(|y| screen(c).lines().nth(*y).unwrap().contains(&format!(" {name} "))).unwrap(); let from = a_set(&screen(c)); (y, screen(c).lines().nth(y).unwrap().chars().skip(from).collect::<String>()) };
        fn a_set(text: &str) -> usize { let line = text.lines().find(|l| l.contains("SETTINGS")).unwrap(); line[..line.find("SETTINGS").unwrap()].chars().count() }
        let (y, on) = row(&c, "ALPHA"); let (_, off) = row(&c, "BETA"); let (_, get) = row(&c, "GAMMA"); let (_, bad) = row(&c, "DELTA");
        let count = |s: &str| s.chars().filter(code).count();
        assert_eq!((count(&on), count(&off), count(&get), count(&bad)), (5, 5, 2, 2), "{}", screen(&c));
        assert!(on != off && bad.contains("Reinstall") && ![&on, &off, &get, &bad].iter().any(|l| l.contains(['<', '>'])));
        let (_, setting) = row(&c, "Language"); assert!(count(&setting) == 2 && !setting.contains('<'), "{setting}");
        // The trash removes, and the rest of the row turns it off.
        let x = a.layout.set.value_x;
        // It asks first, and only the same again is a yes: neither another key nor waiting.
        let trash = |a: &mut App, at: Instant| { a.handle(Input::Click(x + 18, y), at); a.take_requests() };
        assert!(trash(&mut a, t).is_empty()); let mut asking = Canvas::new(120, 40); a.draw(&mut asking, t); assert!(row(&asking, "ALPHA").1.contains("Remove?"));
        a.draw(&mut c, after(t, 5000)); assert!(!screen(&c).contains("Remove?") && trash(&mut a, after(t, 5100)).is_empty());
        a.handle(Input::Down, after(t, 5200)); assert!(trash(&mut a, after(t, 5300)).is_empty());
        assert_eq!(trash(&mut a, after(t, 5400)), [Request::Remove("alpha".into())]);
        a.handle(Input::Click(x + 22, y), t); assert_eq!(a.take_requests(), [Request::Toggle("alpha".into())]);
        // With words where the window keeps nothing.
        a.set_look(Look::Shapes, false); let mut c = Canvas::new(120, 40); a.draw(&mut c, t); let text = screen(&c);
        assert!(!text.contains(|c| code(&c)) && text.contains("X Remove") && text.contains("Download") && text.contains("Off"), "{text}");
        for _ in 0..2 { assert!(a.take_requests().is_empty()); a.handle(Input::Click(x + 16, y), t); } assert_eq!(a.take_requests(), [Request::Remove("alpha".into())]);
    }
    #[test] fn large_values_can_be_drawn_cell_by_cell() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true);
        let mut lines: Vec<String> = (0..7).map(|i| format!("tile c{i} {}", format!("{:04x}", i + 1).repeat(32))).collect();
        lines.extend("0123456789".chars().map(|ch| format!("figure 0 {ch} c0,-,c1/c2,c3,c4/c5,c5,c5")));
        lines.extend(["figure 0 . -/-/c6".into(), "large cpu ram".into(), "keep".into()]);
        lines.extend("0123456789.".chars().map(|ch| format!("glyph 0 {ch} ###/###/###/###/###/###")));
        lines.extend("0123456789.".chars().map(|ch| format!("ascii 0 {ch} |||,|||,|||")));
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        a.set_modules(vec![module("big", Status::On, &lines)], t);
        a.ingest(snapshot(1, 5.0, &(1..=20).map(|p| (p, Some(1.0), 1)).collect::<Vec<_>>()), t);
        for i in 0..200 { a.sample(Some(18.2), Some((9, 10)), after(t, i * 250)); a.draw(&mut Canvas::new(120, 34), after(t, i * 250)); }
        (a.target_cpu, a.shown_cpu) = (18.2, 18.2);
        let at = after(t, 50_000);
        let mut frame = |look, keeps, w, h| {
            a.set_look(look, keeps); let mut c = Canvas::new(w, h); let mut sent = String::new();
            a.draw(&mut c, at); a.draw(&mut c, after(at, 40)); c.flush(&mut sent); (screen(&c), sent)
        };
        let code = |c: char| ('\u{ef20}'..='\u{ef7f}').contains(&c);
        for look in [Look::Memory, Look::Own, Look::Symbols] {
            // 3 by 3 cells for each figure, without space between them, and the sign as ordinary text on the last line.
            let (text, sent) = frame(look, true, 120, 34);
            let row = |n: usize| text.lines().nth(4 + n).unwrap().chars().skip(3).take(13).collect::<Vec<_>>();
            let (top, last) = (row(0), row(2));
            assert!(text.lines().nth(3).unwrap().chars().skip(3).take(12).all(|c| c == ' '), "a blank line below the title: {text}");
            assert!(code(top[0]) && top[1] == ' ' && code(top[2]) && top[3] == top[0] && top[6] == ' ' && code(top[7]) && top[10] == ' ', "{look:?} {text}");
            assert!(last[..10].iter().all(|c| code(*c)) && last[10..12] == ['%', ' '] && last[6] != last[5], "{look:?} {text}");
            assert!(!text.contains(|c| c as u32 >= FIRST_DRAWING as u32), "none of our codes: {text}");
            // Seven cells in four places, and each one once.
            assert!(sent.contains(";1;16;1;2;32;1{ @"), "{look:?}");
        }
        // Where the window keeps nothing, the square dots of the module, with the sign beside them. Without room, the title.
        let (text, _) = frame(Look::Shapes, false, 120, 34);
        assert!(!text.contains(code) && text.lines().nth(5).unwrap().contains("⣿ %"), "{text}");
        let (text, _) = frame(Look::Memory, true, 60, 12); assert!(text.contains("18.2%"), "{text}");
        a.settings.drawing = Drawing::Ascii; let mut c = Canvas::new(120, 34); a.draw(&mut c, at);
        assert!(screen(&c).contains("||| ||| ||| ||| %"), "{}", screen(&c));
        // The largest size that fits, and only its cells take a place.
        let mut big: Vec<String> = (0..40).map(|i| format!("tile d{i} {}", format!("{:04x}", i + 100).repeat(32))).collect();
        let row = |from: usize| (from..from + 5).map(|i| format!("d{i}")).collect::<Vec<_>>().join(",");
        big.extend("0123456789".chars().map(|ch| format!("figure 1 {ch} {}/{}/{}/{}/{}", row(0), row(5), row(10), row(15), row(20))));
        big.push("figure 1 . -/-/-/-/d39".into());
        let mut m = a.modules()[0].clone(); let small = m.clone(); for line in &big { assert!(m.output.read(line), "{line}"); }
        a.set_modules(vec![m], at); a.settings.drawing = Drawing::Auto; a.set_look(Look::Memory, true);
        for (w, h, wide) in [(150, 40, 17), (150, 24, 11), (82, 40, 11)] {
            let mut c = Canvas::new(w, h); let mut sent = String::new(); a.draw(&mut c, at); c.flush(&mut sent); let text = screen(&c);
            let line = text.lines().find(|l| l.contains('%') && l.contains(code) && !l.contains("CPU")).unwrap_or_else(|| panic!("{w}x{h} {text}"));
            assert_eq!(line.chars().skip(3).position(|c| c == '%'), Some(wide - 1), "{w}x{h} {text}");
            // 14 places or 4, less those that were already there, and the few icons that had them before.
            assert!((if wide == 17 { 14..=18 } else { 0..=8 }).contains(&sent.matches("\x1bP1;").count()), "{w}x{h} {}", sent.matches("\x1bP1;").count());
        }
        a.settings.drawing = Drawing::Ascii; a.set_modules(vec![small], at); a.draw(&mut c, at);
        // Light behind them: the same characters, and nothing in ASCII.
        let mut m = a.modules()[0].clone(); m.output.glow = 100; a.set_modules(vec![m], at);
        let mut lit = Canvas::new(120, 34); a.draw(&mut lit, at); assert_eq!(screen(&lit), screen(&c));
        a.settings.drawing = Drawing::Auto; a.set_look(Look::Memory, true); let mut lit = Canvas::new(120, 34); a.draw(&mut lit, at);
        let panel = Canvas::near(lit.theme.panel); let of = |x: usize, y: usize| lit.cells[y * 120 + x].bg;
        assert!(of(6, 5) != panel && of(6, 5) != of(14, 5) && of(35, 5) == panel && of(6, 1) != panel, "{:?}", of(6, 5));
        for (w, h) in [(56, 12), (56, 40), (100, 22), (400, 60)] { a.draw(&mut Canvas::new(w, h), at); }
        let mut m = a.modules()[0].clone(); m.output.glow = 0; a.set_modules(vec![m], at);
        // With one digit less, the rest stays where it was.
        (a.target_cpu, a.shown_cpu) = (8.2, 8.2); let shorter = at + Duration::from_secs(1);
        a.settings.drawing = Drawing::Auto; a.set_look(Look::Memory, true); let mut c = Canvas::new(120, 34); a.draw(&mut c, shorter); let text = screen(&c);
        let last = text.lines().nth(6).unwrap().chars().skip(3).take(13).collect::<Vec<_>>();
        assert!(last[..3] == [' '; 3] && last[3..10].iter().all(|c| code(*c)) && last[10..12] == ['%', ' '], "{text}");
    }
    #[test] fn a_drawing_is_sent_as_the_window_expects() {
        let mut dots = [0u32; 32]; (dots[0], dots[7], dots[31]) = (0x8000_0001, 0x0001_0000, 0x4000_0000);
        let mut out = String::new(); send(&mut out, 26, 'x', Some(dots));
        let cells: Vec<Vec<String>> = out.strip_prefix("\x1bP1;26;1;16;1;2;32;1{ @").unwrap().strip_suffix("\x1b\\").unwrap().split(';').map(|c| c.split('/').map(str::to_owned).collect()).collect();
        assert_eq!((cells.len(), cells[0].len(), cells[1].len()), (2, 6, 6));
        assert_eq!((cells[0][0].as_str(), cells[1][0].as_str()), ("@???????????????", "???????????????@"));
        assert_eq!((&cells[0][1][15..], &cells[0][5][..2]), ("A", "?A"));
        // One of ours goes back to its place as it was.
        out.clear(); send(&mut out, 24, '\u{e901}', None);
        assert!(DRAWINGS.contains(out.split_once("{ @").unwrap().1.trim_end_matches("\x1b\\")) && out.matches(';').count() == 8);
    }
    #[test] fn a_module_can_have_a_detailed_view() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(140, 36);
        let lines = ["data 0 Charge|80%|80", "card 0 State|On battery|3 h left", "card 1 Energy|40 / 50 Wh||80", "group 0 Battery", "group 1 Power", "fact 8 Voltage|12 V", "chart 0 Last 24 h|80%|100%,50%,0%|21:00,9:00,21:00|20,40+,60,80-,100|battery,plugged,saver", "trend 0 30,50,70", "chart 1 Power|6 W|12 W,6 W|-5 min,now|50,60", "fact 0 Health|92%", "fact 1 Cycles|213"];
        let modules = |status| vec![module("alpha", Status::On, &["data 0 A|1"]), module("cell", status, &lines)];
        a.set_modules(modules(Status::On), t); a.draw(&mut c, t); let general = screen(&c);
        assert!(general.contains(" 1 details ") && general.contains("1 details  "), "{general}");
        a.handle(Input::Char('1'), t); a.draw(&mut c, t);
        let text = screen(&c);
        assert!(["dotop / CELL", "├─ LAST 24 H 80% ─", "■ battery ■ plugged ■ saver ", "100%", "50%", " 0%", "21:00", "9:00", "POWER 6 W", "Health", "213", "┌─ STATE ─", "3 h left", "40 / 50 Wh", "├─ BATTERY ─", "Voltage", "⣿"].iter().all(|p| text.contains(p)), "{text}");
        a.handle(Input::Char('1'), t); a.draw(&mut c, t); assert_eq!(screen(&c), general);
        // A click on its box opens it, and on the way back closes it. Turned off, it closes by itself.
        let (x, y) = { let v = &a.view_areas[0]; (v.0 + 3, v.1 + 1) };
        a.handle(Input::Click(x, y), t); a.draw(&mut c, t); assert_eq!(screen(&c), text);
        a.handle(Input::Click(2, 0), t); assert!(a.view().is_some()); a.handle(Input::Click(2, 35), t); a.draw(&mut c, t); assert_eq!(screen(&c), general);
        a.handle(Input::Char('1'), t); assert!(a.view().is_some());
        for (w, h) in [(56, 12), (56, 40), (90, 14), (400, 60)] { for d in [Drawing::Ascii, Drawing::Blocks, Drawing::Braille] {
            a.settings.drawing = d; let mut c = Canvas::new(w, h); a.draw(&mut c, t); assert!(d != Drawing::Ascii || screen(&c).is_ascii(), "{}", screen(&c));
        }}
        a.set_modules(modules(Status::Off), t); a.draw(&mut c, t); assert!(screen(&c).contains("PROCESS ("));
    }
    #[test] fn boxes_keep_the_gaps_of_the_graphs() {
        for panels in 2..=5 { for w in [90, 120, 150, 212, 300] {
            let width = (w - 1 - panels) / panels;
            let place = |i: usize| { let x = 1 + i * (width + 1); (x, if i + 1 == panels { w - 1 - x } else { width }) };
            let gaps: Vec<usize> = (1..panels).map(|i| place(i).0 - 1).collect();
            for boxes in 1..=panels * 2 {
                let all = under(boxes, panels, place);
                assert_eq!((all.len(), all[0].0, all[boxes - 1].0 + all[boxes - 1].1), (boxes, 1, w - 1));
                assert!(all.windows(2).all(|b| b[0].0 + b[0].1 + 1 == b[1].0), "one blank between boxes: {all:?}");
                let own: Vec<usize> = all.iter().skip(1).map(|b| b.0 - 1).collect();
                assert!(if boxes <= panels { own.iter().all(|g| gaps.contains(g)) } else { gaps.iter().all(|g| own.contains(g)) }, "{panels} {boxes} {w}");
            }
        }}
    }
    #[test] fn the_speed_goes_on_the_graph_and_units_are_a_setting() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 34);
        a.draw(&mut c, t); assert!(!screen(&c).contains("GHz"));
        a.cpu_mhz = Some(2837); a.set_modules(vec![module("beta", Status::On, &["detail cpu 62 °C"])], t); a.draw(&mut c, t);
        assert!(screen(&c).contains(" 2.84 GHz | 62 °C ─"), "{}", screen(&c));
        a.handle(Input::Char('s'), t); for _ in 0..6 { a.handle(Input::Down, t); }
        a.draw(&mut c, t); assert!(screen(&c).contains("MiB/s"));
        a.handle(Input::Right, t); a.draw(&mut c, t);
        assert!(screen(&c).contains("Mbit/s") && a.take_changes() == [Item::Units] && a.settings.units == Units::Bits);
        // Letters that used to change the drawing: now it is only in the settings.
        a.handle(Input::Escape, t); a.handle(Input::Char('a'), t); a.handle(Input::Char('d'), t);
        assert!(a.take_changes().is_empty() && a.settings.drawing == Drawing::Auto);
    }
    #[test] fn a_module_can_show_the_values_in_large_characters() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(238, 40);
        let glyphs: Vec<String> = "0123456789.%".chars().flat_map(|ch| [(0, "###/#.#/###"), (1, "#####/#...#/#...#/#...#/#...#/#...#/#####")].map(|(size, d)| format!("glyph {size} {ch} {d}"))).collect();
        let mut lines: Vec<&str> = glyphs.iter().map(String::as_str).collect();
        lines.extend(["ascii 0 0  _ ,| |,|_|", "ascii 0 9  _ ,|_|, _|", "ascii 0 .  , ,.", "ascii 0 % o /, / ,/ o", "large ram modules", "graph 0 NPU|12%|12"]);
        let view = |status, readings| { let mut v = module("big", status, &lines); v.output.readings = readings; v };
        a.settings.drawing = Drawing::Blocks;
        a.ingest_gpu(gpu(40.0, &[]), t); a.draw(&mut c, t);
        for i in 0..200 { a.sample(Some(90.0), Some((9, 10)), after(t, i * 250)); a.draw(&mut c, after(t, i * 250)); }
        (a.memory, a.target_ram, a.shown_ram) = (Some((9, 10)), 90.0, 90.0);
        let at = after(t, 50_000);
        a.draw(&mut c, at); let before = screen(&c);
        a.set_modules(vec![view(Status::On, 1)], at); a.draw(&mut c, at);
        let text = screen(&c);
        // Four graphs of 59 columns: RAM is the third and the NPU the fourth.
        let part = |line: usize, panel: usize| text.lines().nth(line + 1).unwrap().chars().skip(1 + panel * 59).take(58).collect::<String>();
        assert!(!part(7, 0).contains('├') && !part(7, 1).contains('├') && part(3, 2).contains("▀▀▀▀▀ ▀▀▀▀▀") && part(3, 3).contains("▀▀▀▀▀"), "{text}");
        // A division of the panel: its lines join the border, and the value is not repeated in the title.
        assert!(part(1, 2).starts_with("┌─ RAM ──") && part(1, 2).contains('┬') && part(7, 2).starts_with("├──") && part(7, 2).contains('┘'), "{text}");
        assert!(part(1, 1).contains("GPU 40.0%") && part(10, 2).contains('▀'), "the rest stays: {text}");
        // With graphs in braille they are also in braille, with round corners.
        a.settings.drawing = Drawing::Braille; let mut fine = Canvas::new(238, 40); a.draw(&mut fine, at);
        let row = screen(&fine).lines().nth(4).unwrap().chars().skip(121).take(5).collect::<String>();
        assert_eq!(row, "⣾⠛⠛⠛⣷", "{}", screen(&fine));
        // Smaller when there is less room, and nothing if it does not fit or in ASCII.
        let mut low = Canvas::new(150, 24); a.draw(&mut low, at); let text = screen(&low);
        assert!(text.contains("⣾⠛⣷ ⣾⠛⣷") && !text.contains("⣾⠛⠛⠛⣷"), "{text}");
        for (w, h) in [(56, 12), (56, 40), (400, 60)] { a.draw(&mut Canvas::new(w, h), at); }
        a.settings.drawing = Drawing::Ascii; a.draw(&mut c, at);
        // In ASCII it uses the text of the module. Without a drawing for some character, the value stays in the title.
        let text = screen(&c);
        assert!(text.contains("|  _   _     _  o / |") && text.contains("| |_| | |   | |  /  |") && text.contains("|  _| |_| . |_| / o |") && text.contains("NPU 12%") && text.is_ascii(), "{text}");
        a.settings.drawing = Drawing::Blocks;
        a.set_modules(vec![view(Status::Off, 2)], at); a.draw(&mut c, at); assert_eq!(screen(&c), before, "no trace");
    }
    #[test] fn modules_add_settings_themes_facts_and_a_column_to_sort_by() {
        let t = Instant::now(); let mut c = Canvas::new(140, 34); let mut a = App::new(Settings::default(), true);
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1), (3, Some(1.0), 1)]), t);
        a.draw(&mut c, t); let before = screen(&c);
        let sea = format!("theme sea Sea|Mar|{}", vec!["102030"; 17].join(","));
        let view = |status| module("beta", status, &["option unit Unit|bytes=MiB|bits=Mbit|auto=Best", "detail cpu 62 °C", &sea, "column I/O", "cell 1 5 KiB|5", "cell 3 9 KiB|9", "show"]);
        a.set_modules(vec![view(Status::On)], t); a.draw(&mut c, t);
        let text = screen(&c);
        assert!(text.contains(" 62 °C ─") && text.contains("E I/O"), "{text}");
        a.handle(Input::Char('e'), t); assert_eq!(pids(&a), [3, 1, 2], "without a number, last");
        let (x, y) = (a.layout.extra_x + 1, a.layout.list_y - 1);
        a.handle(Input::Click(x, y), t); assert_eq!(pids(&a), [1, 3, 2]);
        // Its setting is one more row, and goes round in both directions.
        a.handle(Input::Char('s'), t); for _ in 0..ITEMS.len() { a.handle(Input::Down, t); }
        assert_eq!(a.drawer_rows()[a.editing.unwrap()], DrawerRow::Option(0, 0));
        a.draw(&mut c, t); assert!(screen(&c).contains("Unit") && screen(&c).contains("MiB"));
        a.handle(Input::Right, t); a.handle(Input::Left, t);
        assert_eq!(a.take_requests(), [Request::Set("beta".into(), "unit".into(), "bits".into()), Request::Set("beta".into(), "unit".into(), "auto".into())]);
        // Its theme comes after those of the program.
        for _ in 0..ITEMS.len() - 1 { a.handle(Input::Up, t); }
        for _ in 0..5 { a.handle(Input::Right, t); }
        a.draw(&mut c, t); assert_eq!((a.take_changes(), c.theme.bg, a.theme.as_str()), (vec![Item::Colors], (16, 32, 48), "beta.sea"));
        assert!(screen(&c).contains("Sea"));
        a.handle(Input::Escape, t);
        // Turned off, everything goes back; the theme is remembered for the next time.
        a.set_modules(vec![view(Status::Off)], t); a.settings.colors = Colors::Night; a.set_sort(Sort::Cpu); a.set_sort(Sort::Cpu); a.draw(&mut c, t);
        assert_eq!((c.theme.bg, screen(&c) == before, a.theme.as_str()), (NIGHT.bg, true, "beta.sea"), "{}", screen(&c));
        a.set_modules(vec![view(Status::On)], t); a.draw(&mut c, t); assert_eq!(c.theme.bg, (16, 32, 48));
        for (w, h) in [(56, 12), (72, 20), (75, 20), (400, 60)] { a.draw(&mut Canvas::new(w, h), t); }
    }
    #[test] fn modules_add_data_a_column_and_icons_and_leave_no_trace() {
        let t = Instant::now(); let mut c = Canvas::new(120, 30);
        let mut a = App::new(Settings::default(), true);
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1)]), t);
        a.draw(&mut c, t); let before = screen(&c);
        a.look = Look::Own;
        let on = |status| vec![module("beta", status, &["data 0 Read|3.4 MiB/s|50", "data 1 Write|0 B/s", "column I/O", "cell 2 77 KiB", "show", "icon cpu \u{e907}", "icon process \u{e906}", "icon exe:p2.exe \u{e910}"])];
        a.set_modules(on(Status::On), t); a.draw(&mut c, t);
        let text = screen(&c);
        for part in ["BETA", "Read  3.4 MiB/s", "Write 0 B/s", "I/O", "77 KiB", "\u{e907} CPU", "\u{e906} p1.exe", "\u{e910} p2.exe"] { assert!(text.contains(part), "{part}: {text}"); }
        a.look = Look::Plain;
        // Two modules share the line; in a low window each one takes a single line without a box.
        let two = |a: &mut App| a.set_modules(vec![module("one", Status::On, &["data 0 Read|1 B/s|5"]), module("two", Status::On, &["data 0 Down|2 B/s|5", "data 1 Up|3 B/s"])], t);
        two(&mut a); a.draw(&mut c, t);
        assert!(screen(&c).lines().any(|l| l.contains("┌─ ONE ─") && l.contains("┌─ TWO ─")), "{}", screen(&c));
        let mut low = Canvas::new(120, 22); a.draw(&mut low, t);
        assert!(screen(&low).lines().any(|l| l.contains("TWO") && l.contains("Down 2 B/s") && l.contains("Up 3 B/s")) && !screen(&low).contains("─ ONE ─"));
        a.set_modules(on(Status::On), t);
        a.settings.lang = Lang::Es; a.draw(&mut c, t); assert!(screen(&c).contains("BETA-ES")); a.settings.lang = Lang::En;
        a.settings.drawing = Drawing::Ascii; a.set_modules(on(Status::On), t); a.draw(&mut c, t); assert!(!screen(&c).contains(|c| matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{2800}'..='\u{28ff}')), "no icons in ASCII: {}", screen(&c)); a.settings.drawing = Drawing::Auto;
        for (w, h) in [(56, 12), (70, 18), (200, 60)] { a.set_modules(on(Status::On), t); a.draw(&mut Canvas::new(w, h), t); }
        a.set_modules(on(Status::Off), t); a.draw(&mut c, t);
        assert_eq!(screen(&c), before);
    }
    #[test] fn cpu_detail_click_and_back_with_small_grid(){
        let t=Instant::now();let mut a=App::new(Settings::default(),true);a.enable_cpu_detail();
        let mut c=Canvas::new(120,38);a.draw(&mut c,t);
        a.handle(Input::Click(3,3),t);assert!(a.cpu_detail_open());
        a.ingest_cpu_detail(CpuDetailView{name:"CPU Demo".into(),logical:14,physical:Some(12),sockets:Some(1),base_mhz:Some(1300),current_mhz:Some(900),uptime_secs:100,usages:vec![Some(25.0);14],threads:Some(100),handles:None,l1_kb:None,l2_kb:None,l3_kb:None},t);
        a.draw(&mut c,t);assert!(screen(&c).contains("CPU Demo")&&screen(&c).contains(" 14 ─"));
        let d=a.cpu_detail.clone().unwrap();a.ingest_cpu_detail(d,t+Duration::from_secs(2));
        a.draw(&mut c,t+Duration::from_secs(2));assert!(screen(&c).chars().any(|ch|('\u{2801}'..='\u{28ff}').contains(&ch)));
        // One grid from side to side, with shared lines.
        let text=screen(&c);assert!(text.contains('┼')&&text.lines().nth(3).unwrap().starts_with(" ┌ 01 ─")&&text.lines().nth(3).unwrap().trim_end().chars().count()==119,"{text}");
        // The facts are a table in the cells left over.
        assert!(text.contains("│ Logical ")&&text.contains(" 14 │"),"{text}");
        for total in [1,2,4,6,8,12,14,16,20,24,32,64,128,256]{for (w,h) in [(54,9),(118,27),(118,33),(210,52)]{
            let p=cpu_plan(total,11,w,h);
            assert!(p.cols*13<w&&p.rows*4<p.height&&p.height+p.strip==h&&(!p.beside||p.cols*p.rows>total),"{total} {w} {h}");
        }}
        let p=cpu_plan(14,11,148,39);assert_eq!((p.cols,p.rows,p.beside),(4,4,true));
        let p=cpu_plan(8,11,118,27);assert_eq!((p.cols,p.rows,p.beside),(4,2,false));
        a.settings.drawing=Drawing::Ascii;a.draw(&mut c,t+Duration::from_secs(2));let text=screen(&c);assert!(text.is_ascii()&&text.contains("+ 02 ---")&&!text.contains("++"),"{text}");a.settings.drawing=Drawing::Auto;
        let mut small=Canvas::new(56,12);a.draw(&mut small,t);a.handle(Input::PageDown,t);a.draw(&mut small,t);
        assert!(a.handle(Input::Escape,t));assert!(!a.cpu_detail_open()&&a.cpu_histories.is_empty());
    }
    #[test] fn language_changes_only_in_settings() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true);
        a.handle(Input::Char('l'), t); a.handle(Input::Char('L'), t);
        assert_eq!(a.settings.lang, Lang::En); assert!(a.take_changes().is_empty());
        a.handle(Input::Char('s'), t); a.handle(Input::Right, t);
        assert_eq!(a.settings.lang, Lang::Es); assert_eq!(a.take_changes(), [Item::Lang]);
    }
    #[test] fn simple_view_toggles_gpu_and_discards_old_samples() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(120, 30);
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1)]), t);
        a.ingest_gpu(gpu(40.0, &[(2, 40.0)]), t); a.handle(Input::Char('g'), t);
        a.handle(Input::Char('v'), t); a.draw(&mut c, t);
        assert!(!a.settings.gpu && !a.has_gpu() && a.gpu.is_empty());
        assert_eq!(pids(&a), [1, 2]); assert_eq!(a.take_changes(), [Item::Gpu]);
        assert!(screen(&c).contains("CPU") && screen(&c).contains("RAM") && !screen(&c).contains("GPU"));
        a.ingest_gpu(gpu(99.0, &[(2, 99.0)]), t); assert!(a.gpu.is_empty());
        assert!(!Settings::parse(&a.settings.text(&Default::default())).gpu);
        a.handle(Input::Char('V'), t); a.draw(&mut c, t);
        assert!(a.settings.gpu && a.has_gpu() && a.gpu.is_empty());
        a.ingest_gpu(gpu(12.0, &[(2, 12.0)]), t); assert_eq!(a.gpu.back().unwrap().1, 12.0);
    }
    #[test] fn holds_place_while_scrolling_and_follows_selection() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(100, 30);
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1)]), t);
        a.draw(&mut c, t);
        a.handle(Input::Down, t);
        assert_eq!(a.selected_index(), Some(0));
        a.ingest(snapshot(2, 5.0, &[(1, Some(1.0), 1), (2, Some(5.0), 1)]), after(t, 1000));
        assert_eq!(pids(&a), [1, 2]);
        a.ingest(snapshot(3, 5.0, &[(1, Some(1.0), 1), (2, Some(5.0), 1)]), after(t, 2000));
        assert_eq!(pids(&a), [2, 1]);
        assert_eq!(a.selected_index(), Some(1));
    }
    #[test] fn search_filters_by_name_or_pid_and_esc_restores() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut c = Canvas::new(100, 30);
        let named = |seq, cpu: [f64; 4]| {
            let mut s = snapshot(seq, 5.0, &[(11, Some(cpu[0]), 1), (12, Some(cpu[1]), 1), (13, Some(cpu[2]), 1), (120, Some(cpu[3]), 1)]);
            for (r, name) in s.rows.iter_mut().zip(["Chrome.exe", "qemu system.exe", "code.exe", "chrome.exe"]) { r.name = name.into(); }
            s
        };
        a.ingest(named(1, [1.0, 9.0, 5.0, 3.0]), t);
        a.draw(&mut c, t);
        a.handle(Input::Char('f'), t);
        // Letters that are shortcuts are text here: Q does not quit and C does not sort.
        for ch in "CHro".chars() { assert!(a.handle(Input::Char(ch), t)); }
        a.draw(&mut c, t);
        assert_eq!((a.matches, &pids(&a)[..2]), (2, &[120, 11][..]));
        assert!(screen(&c).contains("PROCESS (2/4)") && screen(&c).contains("Search: chro") && !screen(&c).contains("code.exe"));
        // The selection never leaves the matches, and they are sorted again with each sample.
        for _ in 0..2 { a.handle(Input::End, t); } // the first one only shows the selection
        assert_eq!(a.selected.as_ref().unwrap().0, 11);
        a.last_scroll = None;
        a.ingest(named(2, [8.0, 9.0, 5.0, 3.0]), after(t, 1000));
        assert_eq!((a.matches, a.selected_index()), (2, Some(0)));
        // Enter keeps the filter and gives the letters back.
        a.handle(Input::Enter, t); a.handle(Input::Char('p'), t);
        assert!(a.sort == Sort::Pid && a.matches == 2);
        a.draw(&mut c, after(t, 1100));
        assert!(screen(&c).contains("F chro"));
        // The first Esc shows everything again, the second one quits.
        assert!(a.handle(Input::Escape, t) && a.matches == 4 && a.selected_index() == Some(0));
        a.handle(Input::Char('/'), t);
        for ch in " qemu s".chars() { a.handle(Input::Char(ch), t); }
        assert_eq!((a.matches, a.rows[0].pid), (1, 12));
        for _ in 0..9 { a.handle(Input::Backspace, t); }
        assert_eq!(a.matches, 4);
        for ch in "12".chars() { a.handle(Input::Char(ch), t); }
        assert_eq!(a.matches, 2); // PID 12 and 120
        for ch in "zz".chars() { a.handle(Input::Char(ch), t); }
        a.handle(Input::Down, t); a.draw(&mut c, after(t, 1200));
        assert!(a.matches == 0 && screen(&c).contains("No process matches"));
        assert!(a.handle(Input::Escape, t)); assert!(!a.handle(Input::Escape, t));
    }
    #[test] fn idle_frames_send_nothing_and_any_size_is_safe() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let mut out = String::new();
        let rows: Vec<_> = (1..400).map(|i| (i, Some(f64::from(i) / 40.0), u64::from(i))).collect();
        a.ingest(snapshot(1, 50.0, &rows), t);
        for i in 0..240 { a.sample(Some(f64::from(i % 100)), Some((u64::from(i as u8), 255)), after(t, i as u64 * 250)); }
        for (style, card) in [Drawing::Braille, Drawing::Blocks, Drawing::Ascii].into_iter().flat_map(|s| [(s, None), (s, gpu(40.0, &[(5, 40.0)]))]) {
            a.settings.drawing = style;
            a.ingest_gpu(card, after(t, 60_000));
            for (w, h) in [(1, 1), (56, 12), (57, 17), (80, 25), (120, 30), (400, 120)] {
                let mut c = Canvas::new(w, h);
                for ms in [0, 500, 3000] { a.draw(&mut c, after(t, ms)); c.flush(&mut out); }
                for i in [Input::End, Input::PageUp, Input::Wheel(-200), Input::Wheel(500), Input::Click(w, h), Input::Click(3, 6), Input::Home, Input::Char('f'), Input::Char('p'), Input::Down, Input::Char('9'), Input::PageDown, Input::Backspace, Input::Escape, Input::Char('s'), Input::Down, Input::Right, Input::Left, Input::Down, Input::Click(w.saturating_sub(5), h / 2), Input::Escape] {
                    assert!(a.handle(i, t)); a.draw(&mut c, after(t, 3100));
                }
            }
        }
        let mut c = Canvas::new(80, 25);
        a.handle(Input::Char(' '), after(t, 20_000));
        for ms in 0..80 { a.draw(&mut c, after(t, 20_000 + ms * 100)); }
        c.flush(&mut out); assert!(!out.is_empty());
        a.draw(&mut c, after(t, 28_050)); c.flush(&mut out);
        assert!(out.is_empty(), "{out:?}");
    }
    #[test] fn settings_split_the_screen_and_report_changes() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true);
        a.storage = Storage::Saved;
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1)]), t);
        a.ingest_gpu(gpu(70.0, &[(2, 60.0)]), t);
        let mut wide = Canvas::new(120, 30);
        a.handle(Input::Char('s'), t); a.draw(&mut wide, t);
        let text = screen(&wide);
        assert!(text.contains("SETTINGS") && text.contains("p1.exe") && text.contains("Saved in dotop.ini"), "{text}");
        assert_eq!(a.layout.set.y, 3, "drawer starts immediately under its title");
        assert_eq!(a.layout.list_w, 120 - SETTINGS_WIDTH);
        assert!(text.lines().nth(2).unwrap().chars().skip(120 - SETTINGS_WIDTH).collect::<String>().contains("SETTINGS"));
        let (button_x, _, button_y) = a.layout.settings_toggle.unwrap();
        a.handle(Input::Click(button_x, button_y), t); a.draw(&mut wide, t);
        assert!(a.editing.is_none() && a.layout.list_w == 120);
        let (button_x, _, button_y) = a.layout.settings_toggle.unwrap();
        a.handle(Input::Click(button_x, button_y), t); a.draw(&mut wide, t);
        assert!(a.editing.is_some() && a.layout.list_w == 120 - SETTINGS_WIDTH);
        // Arrows act on the settings and not on the list.
        a.handle(Input::Down, t); a.handle(Input::Right, t);
        assert_eq!((a.settings.colors, a.selected.is_none()), (Colors::Amber, true));
        assert_eq!(a.take_changes(), [Item::Colors]);
        a.draw(&mut wide, t);
        assert_eq!(wide.theme.bg, AMBER.bg);
        // Click on the arrows of the first row, and on the list.
        let set = a.layout.set;
        a.handle(Input::Click(set.value_x + 21, set.y), t);
        assert_eq!((a.settings.lang, a.editing), (Lang::Es, Some(0)));
        a.handle(Input::Click(5, a.layout.list_y), t);
        assert_eq!(a.selected_index(), Some(0));
        // Hiding the graphics card also removes its order.
        a.handle(Input::Char('g'), t); assert_eq!(pids(&a), [2, 1]);
        for _ in 0..9 { a.handle(Input::Down, t); }
        a.handle(Input::Up, t); a.handle(Input::Enter, t); a.handle(Input::Down, t); a.draw(&mut wide, t);
        assert!(!a.has_gpu() && pids(&a) == [1, 2] && screen(&wide).contains("Desactivada"));
        // Too small for the panel: the name, the same upside down, and the size it needs.
        assert!((0..LOGO.len()).all(|y| LOGO[y].chars().rev().eq(LOGO[LOGO.len() - 1 - y].chars())));
        for (w, h) in [(55, 11), (55, 40), (120, 11), (31, 7), (30, 20), (26, 1)] {
            let mut card = Canvas::new(w, h); a.draw(&mut card, t); let text = screen(&card);
            assert!(text.contains("Agranda la ventana (56x12)"), "{w}x{h}: {text}");
            assert_eq!(text.contains('\u{28ff}'), w >= 31 && h >= 7, "{w}x{h}: {text}");
        }
        // With our drawings, the logo takes the places of the icons, which are sent again when the panel is back.
        assert!(FINE_LOGO.lines().count() == 6 && FINE_LOGO.lines().all(|l| l.len() == 28));
        let last = FINE_LOGO.bytes().max().unwrap() - b'0';
        assert!(usize::from(last) < ICONS.count() * 2 && LOGO_DRAWINGS.split_once('@').unwrap().1.matches(';').count() == usize::from(last));
        let mut b = App::new(Settings::default(), true); let mut sent = String::new(); b.set_look(Look::Memory, true);
        for (w, h, logo, icon) in [(80, 25, false, false), (54, 11, true, false), (54, 10, false, false), (80, 25, false, true)] {
            let mut c = Canvas::new(w, h); b.draw(&mut c, t); c.flush(&mut sent);
            assert_eq!((sent.contains(LOGO_DRAWINGS), sent.contains("\x1bP1;24;1;16;1;2;32;1{ @") && !logo), (logo, icon), "{w}x{h}");
        }
        b.set_look(Look::Own, false); let mut c = Canvas::new(54, 11); b.draw(&mut c, t); assert!(screen(&c).contains('\u{ea00}') && screen(&c).contains("AGPL-3.0"));
        // Every row can be reached in the smallest window.
        let mut small = Canvas::new(MIN_WIDTH, MIN_HEIGHT);
        for i in (0..ITEMS.len()).rev() {
            a.draw(&mut small, t);
            assert!((a.layout.set.first..a.layout.set.first + a.layout.set.count).contains(&i));
            assert_eq!(a.layout.list_w, 0, "narrow drawer takes over the full body");
            a.handle(Input::Up, t);
        }
        assert!(a.handle(Input::Escape, t) && a.editing.is_none());
        assert!(!a.handle(Input::Escape, t));
    }
    #[test] fn the_title_and_the_keys_have_a_blank_line_if_there_is_room() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); a.enable_cpu_detail();
        a.ingest(snapshot(1, 5.0, &(1..60).map(|p| (p, Some(1.0), 1)).collect::<Vec<_>>()), t);
        a.set_modules(vec![module("cell", Status::On, &["data 0 A|1", "card 0 State|x|y", "chart 0 Day|80%|100%,0%|a,b|20,40"])], t);
        let detail = |a: &mut App| a.ingest_cpu_detail(CpuDetailView { name: "Demo".into(), logical: 8, physical: None, sockets: None, base_mhz: None, current_mhz: None, uptime_secs: 1, usages: vec![Some(5.0); 8], threads: None, handles: None, l1_kb: None, l2_kb: None, l3_kb: None }, t);
        let empty = |c: &Canvas, y: usize| screen(c).lines().nth(y).unwrap().trim().is_empty();
        for key in ['\u{0}', '1', 'i', 's'] {
            if key != '\u{0}' { a.handle(Input::Char(key), t); }
            if key == 'i' { detail(&mut a); }
            for h in [20, 30, 50] { let mut c = Canvas::new(110, h); a.draw(&mut c, t); assert!(empty(&c, 1) && empty(&c, h - 2) && !empty(&c, 0) && !empty(&c, 2) && !empty(&c, h - 1), "{key:?} {h} {}", screen(&c)); }
            let mut low = Canvas::new(110, 16); a.draw(&mut low, t); assert!(!empty(&low, 1), "{key:?} {}", screen(&low));
            if key != '\u{0}' { a.handle(Input::Escape, t); }
        }
    }
    #[test] fn split_frames_send_each_area_apart_and_lose_nothing() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let (w, h) = (120, 30);
        let mut c = Canvas::new(w, h); let mut out = String::new();
        let rows = |s: &str| -> Vec<usize> { s.split("\x1b[").filter_map(|p| p.split_once('H')?.0.split_once(';')?.0.parse::<usize>().ok()).map(|y| y - 1).collect() };
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1)]), t);
        a.draw(&mut c, t); c.flush(&mut out);
        let y = under_panels(h);
        a.ingest(snapshot(2, 60.0, &[(1, Some(1.0), 1), (2, Some(50.0), 1)]), after(t, 100)); a.sample(Some(60.0), None, after(t, 100));
        a.draw(&mut c, after(t, 200));
        assert_eq!((a.part(0, h), a.part(1, h), a.part(2, h)), (Part::Above(y), Part::Above(y), Part::Below(y)));
        c.flush_part(&mut out, a.part(0, h));
        assert!(!rows(&out).is_empty() && rows(&out).iter().all(|r| *r < y));
        c.flush_part(&mut out, a.part(2, h));
        assert!(!rows(&out).is_empty() && rows(&out).iter().all(|r| *r >= y));
        // Between both, everything was sent.
        c.flush(&mut out); assert!(out.is_empty());
        // The drawer crosses both areas, and a new size needs the whole screen.
        a.handle(Input::Char('s'), after(t, 300)); assert_eq!(a.part(0, h), Part::All);
        let mut new = Canvas::new(w, h); a.draw(&mut new, after(t, 400)); new.flush_part(&mut out, Part::Above(y));
        assert!(new.sent == new.cells);
    }
    #[test] fn invisible_blank_foreground_does_not_repaint(){
        let mut c=Canvas::new(5,2);let mut out=String::new();
        c.put(0,0,' ',(10,20,30),NIGHT.bg);c.flush(&mut out);
        c.put(0,0,' ',(200,20,30),NIGHT.bg);c.flush(&mut out);assert!(out.is_empty());
        c.put(0,0,'X',(200,20,30),NIGHT.bg);c.flush(&mut out);assert!(out.contains('X'));
    }
    #[test] fn interpolates_history() {
        let t = Instant::now(); let mut q = VecDeque::new();
        push(&mut q, t, 0.0); push(&mut q, after(t, 1000), 100.0);
        assert_eq!(value_at(&q, after(t, 500)).map(f64::round), Some(50.0));
        assert_eq!(value_at(&q, after(t, 5000)), Some(100.0));
    }
    #[test] fn fine_graph_uses_every_dot_row() {
        let t = Instant::now(); let mut q = VecDeque::new();
        for i in 0..80 { push(&mut q, after(t, i * 250), 50.0); }
        let mut c = Canvas::new(20, 9);
        let p = Panel { x: 0, y: 0, w: 20, h: 9, title: "T", large: None, value: String::new(), note: String::new(), level: 0.0, ceiling: 100.0, colors: &NIGHT.cpu };
        // 6 rows of 4 dots: 24 heights. A value of 54% takes 13 dots: three full cells and one dot.
        for (v, edge, full) in [(50.0, ' ', 3), (54.2, '\u{28c0}', 3)] {
            for s in &mut q { s.1 = v; }
            c.clear();
            p.draw(&mut c, &q, Plot { style: Style::Fine, clock: after(t, 15_000), epoch: t, dot: 0.125, delay: GRAPH_DELAY });
            let column: Vec<char> = (1..7).map(|y| c.cells[y * 20 + 10].ch).collect();
            assert_eq!(column.iter().filter(|ch| **ch == '\u{28ff}').count(), full);
            assert_eq!(column[2], edge);
        }
    }
}
