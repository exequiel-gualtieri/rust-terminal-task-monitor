//! Terminal panel: state, animation and drawing. Never touches Windows; it only produces ANSI text.
use crate::model::{GpuSample, Snapshot};
use crate::module_api::{Cells, Datum, Graph, Listing, Request, Status, View};
use crate::settings::{Colors, Drawing, Item, Lang, Settings, GRAPH_TIMES, ITEMS};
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
const SCROLL_HOLD: Duration = Duration::from_millis(1500);
/// Bits of a braille cell: each side, from the bottom up.
const DOTS: [[u32; 4]; 2] = [[0x40, 0x04, 0x02, 0x01], [0x80, 0x20, 0x10, 0x08]];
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
const FRESH_SECS: f64 = 3.0;
const SETTINGS_WIDTH: usize = 45;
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

pub struct Canvas { pub width: usize, pub height: usize, theme: Theme, cells: Vec<Cell>, sent: Vec<Cell> }
impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        let blank = Cell { ch: ' ', fg: NIGHT.text, bg: NIGHT.bg };
        Self { width, height, theme: NIGHT, cells: vec![blank; width * height], sent: Vec::new() }
    }
    fn clear(&mut self) { self.cells.fill(Cell { ch: ' ', fg: self.theme.text, bg: self.theme.bg }); }
    fn put(&mut self, x: usize, y: usize, ch: char, fg: Rgb, bg: Rgb) {
        // Invisible color changes are not worth sending the cell again.
        let q = |c: Rgb| (c.0 / 6 * 6 + 1, c.1 / 6 * 6 + 1, c.2 / 6 * 6 + 1);
        let (fg, bg) = (q(fg), q(bg));
        if x < self.width && y < self.height { self.cells[y * self.width + x] = Cell { ch, fg, bg }; }
    }
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, bg: Rgb) {
        for j in y..y + h { for i in x..x + w { self.put(i, j, ' ', self.theme.text, bg); } }
    }
    /// Writes at most `max` columns and keeps the existing background.
    fn text(&mut self, x: usize, y: usize, max: usize, s: &str, fg: Rgb) {
        for (i, ch) in s.chars().take(max).enumerate() {
            if x + i < self.width && y < self.height {
                let cell = &mut self.cells[y * self.width + x + i];
                cell.fg = fg;
                // Double-width characters would break the row. Icon fonts use the private area, one cell each.
                cell.ch = if ch.is_control() || ch >= '\u{1100}' && !matches!(ch, '\u{2000}'..='\u{26ff}' | '\u{e000}'..='\u{f8ff}') { '?' } else { ch };
            }
        }
    }
    fn text_right(&mut self, right: usize, y: usize, max: usize, s: &str, fg: Rgb) {
        let n = s.chars().count().min(max);
        self.text(right.saturating_sub(n), y, n, s, fg);
    }
    #[allow(dead_code)] // for the demos, which always send everything
    pub fn flush(&mut self, out: &mut String) { self.flush_part(out, Part::All); }
    /// Writes only the changes above or below a row. The rest waits for a later call.
    pub fn flush_part(&mut self, out: &mut String, part: Part) {
        out.clear();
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
            if out.is_empty(){out.push_str("\x1b[?2026h");}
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
            out.push(cell.ch);
            cursor = Some((x + 1, y));
        }
        if !out.is_empty() { out.push_str("\x1b[?2026l"); }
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
struct Layout { list_y: usize, list_h: usize, pid_x: usize, cpu_x: usize, gpu_x: usize, ram_x: usize, extra_x: usize, list_w: usize, set: Rows, settings_toggle: Option<(usize, usize, usize)>, cpu_graph:Option<(usize,usize,usize,usize)> }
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
    fine: bool,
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
            settings, theme: String::new(), column: None, changes: Vec::new(), storage: Storage::None, editing: None, fine, epoch: None, stopped: false, layout: Layout::default(), last_tick: None, modules: None, levels: HashMap::new(), graphs: HashMap::new(), listing: Listing::Idle, requests: Vec::new(), cpu_detail_enabled:false,cpu_detail_open:false,cpu_detail:None,cpu_histories:Vec::new(),cpu_page:0 }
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
    /// Symbol that some module gives to a part of the panel. Without modules there are none.
    fn icon(&self, key: &str) -> Option<char> {
        if self.style() == Style::Ascii { return None; }
        self.working().find_map(|m| m.output.icons.get(key).copied())
    }
    fn process_icon(&self, name: &str) -> Option<char> {
        if self.working().all(|m| m.output.icons.is_empty()) { return None; }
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
    /// Facts of the modules for one of the graphs of the program.
    fn detail(&self, key: &str) -> String { self.working().filter_map(|m| m.output.details.get(key).cloned()).collect::<Vec<_>>().join(" | ") }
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
            while history.len()>61 {history.pop_front();}
        }
        self.cpu_detail=Some(detail);
    }
    fn drawer_rows(&self) -> Vec<DrawerRow> {
        let mut rows: Vec<_> = ITEMS.iter().copied().map(DrawerRow::Setting).collect();
        if let Some(modules) = &self.modules {
            rows.extend([DrawerRow::Spacer, DrawerRow::Header]);
            for (i, m) in modules.iter().enumerate() {
                rows.push(DrawerRow::Module(i));
                if m.update.is_some() && matches!(m.status, Status::On | Status::Off) { rows.push(DrawerRow::Update(i)); }
                if m.status == Status::On { rows.extend((0..m.output.options.len()).map(|o| DrawerRow::Option(i, o))); }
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
    fn remove_setting(&mut self, i: usize) {
        let rows = self.drawer_rows();
        if !self.removable(rows.get(i)) { return; }
        if let DrawerRow::Module(m) = rows[i] { self.requests.push(Request::Remove(self.modules()[m].card.id.clone())); }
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
        if self.cpu_detail_open(){
            match input{
                Input::Quit|Input::Char('q'|'Q')=>return false,
                Input::Escape|Input::Char('i'|'I')|Input::Click(0..=17,0)=>self.toggle_cpu_detail(),
                Input::Char('s'|'S')=>{self.toggle_cpu_detail();self.editing=Some(0);},
                Input::Char(' ')=>self.toggle_pause(now),
                Input::Down|Input::PageDown|Input::Right=>self.cpu_page=self.cpu_page.saturating_add(1),
                Input::Up|Input::PageUp|Input::Left=>self.cpu_page=self.cpu_page.saturating_sub(1),
                Input::Wheel(n)=>self.cpu_page=self.cpu_page.saturating_add_signed(n as isize),
                _=>{}
            }
            return true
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
            Input::Delete | Input::Char('x' | 'X') if self.editing.is_some()=>self.remove_setting(self.editing.unwrap()),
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
            Input::Char('a' | 'A') => { self.settings.drawing = if self.style() == Style::Ascii { Drawing::Auto } else { Drawing::Ascii }; self.changed(Item::Drawing); }
            Input::Char('d' | 'D') => { self.settings.drawing = if self.style() == Style::Fine { Drawing::Blocks } else { Drawing::Braille }; self.changed(Item::Drawing); }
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
                                if self.removable(self.drawer_rows().get(i))&&(l.set.value_x+15..l.set.value_x+23).contains(&x) {self.remove_setting(i);}
                                else{self.activate_setting(i,x>l.set.value_x+1);}
                            }
                        }
                    }
                    return true;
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
        if self.editing.is_some() || self.cpu_detail_open() || self.is_paused() { return Part::All; }
        let y = panel_height(height) + 1;
        if n % 3 == 2 { Part::Below(y) } else { Part::Above(y) }
    }

    pub fn draw(&mut self, c: &mut Canvas, now: Instant) {
        self.tick(now);
        c.theme = self.module_theme(&self.theme).map_or_else(|| theme(self.settings.colors), Theme::from);
        let th = c.theme;
        c.clear();
        let (w, h) = (c.width, c.height);
        if w < MIN_WIDTH || h < MIN_HEIGHT {
            self.layout = Layout::default();
            c.text(0, 0, w, &format!("{} ({MIN_WIDTH}x{MIN_HEIGHT})", self.tr("Enlarge the window", "Agranda la ventana")), th.text);
            return;
        }
        if self.cpu_detail_open(){self.draw_cpu_detail(c);return}
        self.draw_title(c, now);
        let panel_h = panel_height(h);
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
        let gib = |(used, total): (u64, u64)| format!("{:.1} {} {:.1} GiB", used as f64 / 1073741824.0, self.tr("of", "de"), total as f64 / 1073741824.0);
        // The last panel takes the columns left over.
        let place = |i: usize| { let x = 1 + i * (width + 1); (x, if i + 1 == panels { graph_w - 1 - x } else { width }) };
        if monitor_w > 0 {
            let (x, pw) = place(0);
            Panel { x, y: 1, w: pw, h: panel_h, title: &self.with_icon("cpu", "CPU"), value: format!("{:.1}%", self.shown_cpu),
                note: format!("0-{:.0}% | {:.0} s", self.cpu_ceiling, (pw - 4) as f64 * 2.0 * dot), level: self.shown_cpu, ceiling: self.cpu_ceiling, colors: &th.cpu }
                .draw(c, &self.cpu, plot(GRAPH_DELAY));
            if has_gpu {
                let (x, pw) = place(1);
                let memory = if let Gpu::Ready(s) = &self.card { s.memory } else { None };
                Panel { x, y: 1, w: pw, h: panel_h, title: &self.with_icon("gpu", "GPU"), value: if self.gpu.is_empty() { "...".into() } else { format!("{:.1}%", self.shown_gpu) },
                    note: memory.map_or(String::new(), gib), level: self.shown_gpu, ceiling: self.gpu_ceiling, colors: &th.gpu }
                    .draw(c, &self.gpu, plot(self.gpu_delay));
            }
            let (x, pw) = place(own - 1);
            Panel { x, y: 1, w: pw, h: panel_h, title: &self.with_icon("ram", "RAM"), value: format!("{:.1}%", self.shown_ram),
                note: self.memory.map_or(self.tr("N/A", "N/D").into(), gib), level: self.shown_ram, ceiling: 100.0, colors: &th.ram }
                .draw(c, &self.ram, plot(GRAPH_DELAY));
            for (i, (key, g)) in extra.iter().enumerate() {
                let (x, pw) = place(own + i);
                let Some((history, top)) = self.graphs.get(key) else { continue };
                // Between two readings, like the rest: the bar and the graph move without jumps.
                let level = clock.checked_sub(Duration::from_secs_f64(MODULE_DELAY)).and_then(|t| value_at(history, t)).unwrap_or(g.level);
                let color = g.color.unwrap_or(th.accent);
                Panel { x, y: 1, w: pw, h: panel_h, title: &self.with_icon(&format!("module:{}", key.0), &g.title), value: g.value.clone(), note: g.note.clone(), level, ceiling: *top,
                    colors: &[mix(th.panel, color, 0.6), color, mix(color, th.text, 0.45)] }.draw(c, history, plot(MODULE_DELAY));
            }
            for (i, key) in ["cpu", "gpu", "ram"].into_iter().filter(|k| *k != "gpu" || has_gpu).enumerate() {
                let (x, pw) = place(i);
                let text = self.detail(key);
                let need = text.chars().count() + 2;
                // On the border: it never covers what the program shows.
                if need > 2 && need + 4 <= pw { c.text_right(x + pw - 2, panel_h, need, &format!(" {text} "), th.text); }
            }
            let mut table_y = panel_h + 1;
            // A graph without room is shown as one more value of its module.
            let mut modules: Vec<View> = self.working().cloned().collect();
            for ((id, _), g) in rest {
                if let Some(m) = modules.iter_mut().find(|m| m.card.id == *id) { m.output.data.push(Some(Datum { label: g.title.clone(), value: g.value.clone(), level: None })); }
            }
            let measuring: Vec<_> = modules.iter().filter(|m| m.output.data.iter().any(Option::is_some)).collect();
            // Boxes side by side, as many as fit. If the list would be left with few lines, one line per module.
            let across = ((monitor_w - 1) / (BOX + 1)).clamp(1, measuring.len().max(1));
            let tall = |row: &[&View]| 2 + row.iter().map(|m| m.output.data.iter().flatten().count()).max().unwrap_or(0);
            let boxes: usize = measuring.chunks(across).map(tall).sum();
            if monitor_w > BOX + 1 && table_y + boxes + 11 <= h {
                for row in measuring.chunks(across) {
                    let width = (monitor_w - 1 - row.len()) / row.len();
                    for (i, m) in row.iter().enumerate() {
                        let x = 1 + i * (width + 1);
                        let last = i + 1 == row.len();
                        self.draw_box(c, m, (x, table_y), (if last { monitor_w - 1 - x } else { width }, tall(row)));
                    }
                    table_y += tall(row);
                }
            } else {
                for m in measuring {
                    if table_y + 3 >= h { break; }
                    self.draw_module(c, m, table_y, monitor_w);
                    table_y += 1;
                }
            }
            self.draw_table(c, now, table_y, monitor_w);
            let (x,pw)=place(0);self.layout.cpu_graph=Some((x,1,pw,panel_h));
        } else { self.layout = Layout::default(); }
        if let Some(i) = self.editing { self.draw_settings(c, i, monitor_w, 1, settings_w, (width - 4) as f64 * 2.0 * dot); }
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
            ("P", "PID"), ("N", self.tr("name", "nombre")), ("Q", self.tr("quit", "salir")), ("D", self.tr("detail", "detalle")),
            ("I", if self.cpu_detail_enabled {self.tr("CPU view","vista CPU")}else{""}), ("+/-", self.tr("time", "tiempo")), (self.tr("Space", "Espacio"), self.tr("pause", "pausa")), ("A", "ASCII")]
        };
        let mut x = 1;
        for (key, what) in keys.into_iter().filter(|k| !k.1.is_empty()) {
            let need = key.chars().count() + what.chars().count() + 3;
            if x + need > w { break; }
            if key == "S" { self.layout.settings_toggle = Some((x, x + need - 1, h - 1)); }
            c.text(x, h - 1, w, key, th.accent);
            c.text(x + key.chars().count() + 1, h - 1, w, what, th.muted);
            x += need;
        }
    }

    fn draw_cpu_detail(&mut self,c:&mut Canvas){
        let (w,h)=(c.width,c.height);let th=c.theme;
        self.layout=Layout::default();
        c.fill(0,0,w,1,th.panel);
        c.text(1,0,16,self.tr("< General","< General"),th.accent);
        c.text(18,0,w.saturating_sub(18),if self.is_paused(){self.tr("CPU | DETAIL | PAUSED","CPU | DETALLE | PAUSA")}else{self.tr("CPU | DETAIL","CPU | DETALLE")},th.text);
        let Some(info)=self.cpu_detail.as_ref()else{
            c.text(2,2,w-4,if self.is_paused(){self.tr("Paused: press Space to resume","En pausa: pulsa Espacio para continuar")}else{self.tr("Reading CPU details...","Leyendo datos de CPU...")},th.muted);
            c.text(2,h-1,w-4,self.tr("Esc / I Back","Esc / I Volver"),th.accent);return
        };
        c.text(2,1,w-4,&info.name,th.text);
        let fmt=|v:Option<usize>|v.map_or("--".into(),|v|v.to_string());
        let num=|v:Option<u64>|v.map_or("--".into(),|v|v.to_string());
        let freq=|v:Option<u32>|v.map_or("--".into(),|v|format!("{:.2} GHz",v as f64/1000.0));
        let cache=|v:Option<u64>|v.map_or("--".into(),|v|if v>=1024{format!("{:.1} MiB",v as f64/1024.0)}else{format!("{v} KiB")});
        let secs=info.uptime_secs;
        let total=info.logical.max(info.usages.len()).min(256);
        let cols=(w/20).clamp(2,5).min(total.max(1));
        let stats=if h>=17{5}else{3};
        let area=h.saturating_sub(3+stats+1);
        let visible_rows=(area/5).max(1).min(total.max(1).div_ceil(cols));
        let tile_h=(area/visible_rows).clamp(5,10);
        let per_page=cols*visible_rows;
        let pages=total.max(1).div_ceil(per_page);
        self.cpu_page=self.cpu_page.min(pages-1);
        let start=self.cpu_page*per_page;
        let end=(start+per_page).min(total);
        c.text(2,2,w-4,&format!("{}  |  {}/{}  |  {} 60 s",self.tr("Logical processors","Procesadores lógicos"),self.cpu_page+1,pages,self.tr("history","historial")),th.muted);
        let tile_w=(w-2)/cols;
        for i in start..end{
            let j=i-start;let x=1+(j%cols)*tile_w;let y=3+(j/cols)*tile_h;
            let tw=tile_w.saturating_sub(1);let hh=tile_h.saturating_sub(1);
            let val=info.usages.get(i).copied().flatten();
            let title=format!("CPU {:02}",i+1);
            let empty=VecDeque::new();
            let history=self.cpu_histories.get(i).unwrap_or(&empty);
            let clock=history.back().map(|s|s.0).unwrap_or_else(Instant::now);
            let epoch=history.front().map(|s|s.0).unwrap_or(clock);
            let dot=60.0/(tw.saturating_sub(4).max(1) as f64*2.0);
            let plot=Plot{style:self.style(),clock,epoch,dot,delay:0.0};
            Panel{x,y,w:tw,h:hh,title:&title,value:val.map_or("--".into(),|v|format!("{v:.0}%")),note:"60 s".into(),level:val.unwrap_or(0.0),ceiling:100.0,colors:&th.cpu}
                .draw(c,history,plot);
        }
        let y=h-stats-1;
        let cpu=format!("{} {:.1}%  |  {} {}",self.tr("Usage","Uso"),self.shown_cpu,self.tr("Avg. speed","Velocidad media"),freq(info.current_mhz));
        c.text(2,y,w-4,&cpu,th.accent);
        c.text(2,y+1,w-4,&format!("{} {} | {} {} | {} {}",self.tr("Cores","Núcleos"),fmt(info.physical),self.tr("Logical","Lógicos"),info.logical,self.tr("Base","Base"),freq(info.base_mhz)),th.text);
        c.text(2,y+2,w-4,&format!("{} {} | {} {} | {} {}",self.tr("Processes","Procesos"),self.rows.len(),self.tr("Threads","Hilos"),num(info.threads),self.tr("Handles","Identificadores"),num(info.handles)),th.text);
        if stats>=5{
            c.text(2,y+3,w-4,&format!("L1 {} | L2 {} | L3 {}",cache(info.l1_kb),cache(info.l2_kb),cache(info.l3_kb)),th.muted);
            c.text(2,y+4,w-4,&format!("{} {} | {} {}:{:02}:{:02}:{:02}",self.tr("Sockets","Sockets"),fmt(info.sockets),self.tr("Uptime","Tiempo activo"),secs/86400,(secs/3600)%24,(secs/60)%60,secs%60),th.muted);
        }
        c.text(2,h-1,w-4,self.tr("Esc / I Back  |  PgUp/PgDn pages","Esc / I Volver  |  RePág/AvPág páginas"),th.accent);
    }
    fn draw_title(&self, c: &mut Canvas, now: Instant) {
        let th = c.theme;
        let w = c.width;
        let ascii = self.style() == Style::Ascii;
        c.text(1, 0, w, "RUST TERMINAL TASK MONITOR", th.text);
        if w >= 90 { c.text(28, 0, w, self.tr("read-only", "solo lectura"), th.muted); }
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
        c.text(2, y, w - 4, &name, th.accent);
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
        c.text(x + 2, y, w - 4, &format!(" {} ", self.with_icon(&format!("module:{}", m.card.id), &self.own(&m.card.name).to_uppercase())), th.accent);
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
        else { draw_bar(c, x, y, w, level / 100.0, |t| ramp(&th.gpu, t), th.panel, self.style() == Style::Ascii); }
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
        let ascii = self.style() == Style::Ascii;
        let list_h = c.height - y - 2;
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
        self.layout = Layout { list_y: y + 1, list_h, pid_x, cpu_x, gpu_x, ram_x, extra_x: if extra.is_some() { extra_x } else { w }, list_w: w, set: Rows::default(), settings_toggle: None, cpu_graph:None };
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
            if let Some(icon) = r.icon { c.put(2, y, icon, th.accent, bg); }
            c.text(name_x, y, pid_x - 1 - name_x, &r.name, mix(th.fresh, th.text, age / FRESH_SECS));
            if let Some(cell) = extra.and_then(|c| c.1.get(&r.pid)) {
                if let Some(n) = cell.number { draw_bar(c, extra_x, y, bar, n / max_extra, |_| th.accent, bg, ascii); }
                c.text_right(right, y, 9, &cell.text, if cell.number == Some(0.0) { th.muted } else { th.text });
            }
            c.text_right(cpu_x - 1, y, 7, &r.pid.to_string(), th.muted);
            let heat = ramp(&th.cpu, r.shown_cpu / 50.0);
            match r.cpu {
                Some(_) => {
                    draw_bar(c, cpu_x, y, bar, r.shown_cpu / max_cpu, |_| heat, bg, ascii);
                    let color = if r.shown_cpu < 0.05 { th.muted } else { mix(th.text, heat, 0.6) };
                    c.text_right(gpu_x - 1, y, 7, &format!("{:.1}%", r.shown_cpu), color);
                }
                None => c.text_right(gpu_x - 1, y, 7, if r.readable { "..." } else { missing }, th.muted),
            }
            if has_gpu {
                let heat = ramp(&th.gpu, r.shown_gpu / 50.0);
                draw_bar(c, gpu_x, y, bar, r.shown_gpu / max_gpu, |_| heat, bg, ascii);
                let color = if r.shown_gpu < 0.05 { th.muted } else { mix(th.text, heat, 0.6) };
                c.text_right(ram_x - 1, y, 7, &if self.gpu.is_empty() { "...".into() } else { format!("{:.1}%", r.shown_gpu) }, color);
            }
            match r.ram {
                Some(_) => {
                    draw_bar(c, ram_x, y, bar, r.shown_ram / max_ram, |t| ramp(&th.ram, t * 0.8), bg, ascii);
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

impl App {
    fn draw_settings(&mut self, c: &mut Canvas, chosen: usize, x: usize, y: usize, w: usize, seconds: f64) {
        const FIELD: usize = 24; // "< " + 18 + " >"
        let th = c.theme;
        let lines = c.height - y - 2;
        let gap=0;
        c.fill(x, y, w, lines + 1, th.panel);
        c.text(x + 2, y, w - 3, self.tr("SETTINGS", "AJUSTES"), th.accent);
        // The last line is for the note about the file, if there is room.
        let rows=self.drawer_rows();
        let total=rows.len();
        let lines=lines.saturating_sub(gap);
        let room = if lines > total { lines - 1 } else { lines };
        let step = if self.modules.is_none() && room >= total * 2 { 2 } else { 1 };
        let count = total.min(room / step);
        let first = (chosen + 1).saturating_sub(count);
        let value_x = x + w - FIELD - 1;
        self.layout.set = Rows { x, y: y + 1 + gap, value_x, step, first, count };
        for line in first..first+count {
            let y = y + 1 + gap + (line - first) * step;
            if rows[line]==DrawerRow::Spacer {continue;}
            if rows[line]==DrawerRow::Header { c.text(x + 2, y, w - 3, self.tr("MODULES", "MÓDULOS"), th.accent); continue; }
            let on = line == chosen;
            if on { c.fill(x, y, w, 1, th.selected); }
            match rows[line] {
                DrawerRow::List => {
                    let value = match self.listing {
                        Listing::Idle => self.tr("Get list", "Ver lista"), Listing::Checking => self.tr("Checking...", "Consultando"),
                        Listing::Ready { .. } => self.tr("Refresh", "Actualizar"), Listing::Failed => self.tr("Retry", "Reintentar") };
                    c.text(x + 2, y, w.saturating_sub(15), self.tr("Available modules", "Módulos disponibles"), if on { th.text } else { th.muted });
                    c.text_right(x + w - 2, y, 12, value, th.accent);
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
                Item::Gpu => (self.tr("Monitor GPU", "Monitorizar GPU"), if !s.gpu { self.tr("Off", "Desactivada") } else if self.card == Gpu::Missing { self.tr("Not available", "No disponible") } else { self.tr("On", "Activada") }.into()),
            }; (label.into(), value) } else {
                if let DrawerRow::Option(m, o) = rows[line] {
                    let m = &self.modules()[m];
                    let option = &m.output.options[o];
                    (format!("  {}", option.label), option.values[m.chosen.get(o).copied().unwrap_or(0).min(option.values.len() - 1)].1.clone())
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
                (self.own(&m.card.name) + if m.local { " (local)" } else { "" }, value)
                }
            };
            c.text(x + 2, y, w - FIELD - 4, &label, if on { th.text } else { th.muted });
            if self.removable(rows.get(line)){
                c.text(value_x+2,y,13,&value,th.text);
                c.text(value_x+15,y,8,self.tr("X Remove","X Quitar"),th.accent);
            }else{
                let pad=18usize.saturating_sub(value.chars().count())/2;
                c.text(value_x+2+pad,y,18,&value,th.text);
            }
            for (dx, ch) in [(0, "<"), (FIELD - 1, ">")] { c.text(value_x + dx, y, 1, ch, if on { th.accent } else { th.muted }); }
        }
        if room < lines {
            // What the chosen module is for, in place of the note about the file.
            if let DrawerRow::Module(m) | DrawerRow::Update(m) | DrawerRow::Option(m, _) | DrawerRow::Action(m, _) = rows[chosen.min(total - 1)] {
                let m = &self.modules()[m];
                let about = self.own(&m.card.about);
                let version = if m.card.version.is_empty() { String::new() } else { format!("{} ", m.card.version) };
                c.text(x + 2, y + lines + gap, w - 3, &format!("{version}{about}"), th.muted);
                return;
            }
            let (note, color) = match self.storage {
                Storage::None => return,
                Storage::Saved => (self.tr("Saved in taskmon.ini", "Se guarda en taskmon.ini"), th.muted),
                Storage::Failed => (self.tr("Could not save taskmon.ini", "No se pudo guardar taskmon.ini"), th.cpu[2]),
            };
            c.text(x + 2, y + lines + gap, w - 3, note, color);
        }
    }
}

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

/// Bar that advances by fractions of a cell: the last one blends with the background.
/// Empty box with its border.
fn frame(c: &mut Canvas, (x, y): (usize, usize), (w, h): (usize, usize), ascii: bool) {
    let th = c.theme;
    let [tl, tr, bl, br, across, down] = if ascii { ['+', '+', '+', '+', '-', '|'] } else { ['┌', '┐', '└', '┘', '─', '│'] };
    c.fill(x, y, w, h, th.panel);
    for i in 1..w - 1 { c.put(x + i, y, across, th.line, th.panel); c.put(x + i, y + h - 1, across, th.line, th.panel); }
    for j in 1..h - 1 { c.put(x, y + j, down, th.line, th.panel); c.put(x + w - 1, y + j, down, th.line, th.panel); }
    for (cx, cy, ch) in [(x, y, tl), (x + w - 1, y, tr), (x, y + h - 1, bl), (x + w - 1, y + h - 1, br)] { c.put(cx, cy, ch, th.line, th.panel); }
}
fn draw_bar(c: &mut Canvas, x: usize, y: usize, w: usize, level: f64, color: impl Fn(f64) -> Rgb, bg: Rgb, ascii: bool) {
    let th = c.theme;
    let filled = level.clamp(0.0, 1.0) * w as f64;
    for i in 0..w {
        let part = (filled - i as f64).clamp(0.0, 1.0);
        let on = color(i as f64 / w.max(1) as f64);
        if ascii {
            let ch = if part >= 0.75 { '#' } else if part >= 0.25 { '=' } else { '.' };
            c.put(x + i, y, ch, if part >= 0.25 { on } else { th.line }, bg);
        } else {
            c.put(x + i, y, ' ', th.text, mix(mix(bg, th.line, 0.35), on, part * 0.85));
        }
    }
}

struct Panel<'a> { x: usize, y: usize, w: usize, h: usize, title: &'a str, value: String, note: String, level: f64, ceiling: f64, colors: &'a [Rgb; 3] }
impl Panel<'_> {
    fn draw(&self, c: &mut Canvas, history: &VecDeque<(Instant, f64)>, plot: Plot) {
        let th = c.theme;
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let ascii = plot.style == Style::Ascii;
        frame(c, (x, y), (w, h), ascii);
        let title=format!(" {} ",self.title);
        c.text(x+2,y,w.saturating_sub(4),&title,th.muted);
        let value_x=2+title.chars().count();
        let color = ramp(self.colors, self.level / 100.0);
        c.text(x+value_x,y,w.saturating_sub(value_x+1),&format!("{} ",self.value),mix(th.text,color,0.7));
        // The note is left out when it does not fit whole.
        let (used, need) = (value_x+self.value.chars().count()+1,self.note.chars().count()+2);
        if need > 2 && used + need + 2 <= w { c.text_right(x + w - 2, y, need, &format!(" {} ", self.note), th.muted); }
        draw_bar(c, x + 2, y + h - 2, w - 4, self.level / 100.0, |t| ramp(self.colors, t), th.panel, ascii);
        let rows = h - 3;
        if plot.style == Style::Fine { self.draw_fine(c, history, plot, rows); return; }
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
        for _ in 0..7 { a.handle(Input::Down, t); }
        let row = |a: &App| a.drawer_rows()[a.editing.unwrap()];
        assert_eq!(row(&a), DrawerRow::Module(0));
        a.handle(Input::Enter, t); assert_eq!(a.take_requests(), [Request::Toggle("alpha".into())]);
        a.handle(Input::Delete, t); assert!(a.take_requests().is_empty(), "nothing to remove yet");
        a.draw(&mut c, t); assert!(screen(&c).contains("Download") && screen(&c).contains("1.0.0 About alpha"));
        a.set_modules(vec![module("alpha", Status::Downloading { received: 60, total: Some(100) }, &[]), module("beta", Status::On, &["action fix Fix it", "note All right"])], t);
        a.draw(&mut c, t); assert!(screen(&c).contains("60%"));
        a.handle(Input::Enter, t); assert!(a.take_requests().is_empty(), "busy");
        a.handle(Input::Down, t); assert_eq!(row(&a), DrawerRow::Module(1));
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
        let top = text.lines().nth(1).unwrap();
        assert!(["CPU", "GPU", "RAM", "NPU 59%"].iter().all(|p| top.contains(p)), "{text}");
        let right: String = text.lines().skip(2).take(10).map(|l| l.chars().skip(92).collect::<String>()).collect();
        assert!(right.contains(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch)), "its graph is drawn: {text}");
        assert!(text.contains("Memory 1.0 GiB"));
        // Without room for a fourth graph, it is one more value.
        let mut narrow = Canvas::new(70, 30); a.draw(&mut narrow, after(t, 20_000));
        let text = screen(&narrow);
        assert!(!text.lines().nth(1).unwrap().contains("NPU") && text.lines().any(|l| l.contains("│ NPU")), "{text}");
        for (w, h) in [(56, 12), (90, 18), (300, 60)] { a.draw(&mut Canvas::new(w, h), after(t, 21_000)); }
        a.set_modules(vec![module("npu", Status::Off, &[])], after(t, 22_000)); a.draw(&mut c, after(t, 22_000));
        assert!(!screen(&c).lines().take(14).any(|l| l.contains("NPU")) && a.graphs.is_empty());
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
        a.handle(Input::Char('s'), t); for _ in 0..8 { a.handle(Input::Down, t); }
        assert_eq!(a.drawer_rows()[a.editing.unwrap()], DrawerRow::Option(0, 0));
        a.draw(&mut c, t); assert!(screen(&c).contains("Unit") && screen(&c).contains("MiB"));
        a.handle(Input::Right, t); a.handle(Input::Left, t);
        assert_eq!(a.take_requests(), [Request::Set("beta".into(), "unit".into(), "bits".into()), Request::Set("beta".into(), "unit".into(), "auto".into())]);
        // Its theme comes after those of the program.
        for _ in 0..7 { a.handle(Input::Up, t); }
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
        let on = |status| vec![module("beta", status, &["data 0 Read|3.4 MiB/s|50", "data 1 Write|0 B/s", "column I/O", "cell 2 77 KiB", "show", "icon cpu \u{f2db}", "icon process \u{f013}", "icon exe:p2.exe \u{f268}"])];
        a.set_modules(on(Status::On), t); a.draw(&mut c, t);
        let text = screen(&c);
        for part in ["BETA", "Read  3.4 MiB/s", "Write 0 B/s", "I/O", "77 KiB", "\u{f2db} CPU", "\u{f013} p1.exe", "\u{f268} p2.exe"] { assert!(text.contains(part), "{part}: {text}"); }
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
        let mut c=Canvas::new(120,36);a.draw(&mut c,t);
        a.handle(Input::Click(3,3),t);assert!(a.cpu_detail_open());
        a.ingest_cpu_detail(CpuDetailView{name:"CPU Demo".into(),logical:14,physical:Some(12),sockets:Some(1),base_mhz:Some(1300),current_mhz:Some(900),uptime_secs:100,usages:vec![Some(25.0);14],threads:Some(100),handles:None,l1_kb:None,l2_kb:None,l3_kb:None},t);
        a.draw(&mut c,t);assert!(screen(&c).contains("CPU Demo")&&screen(&c).contains("CPU 14"));
        let d=a.cpu_detail.clone().unwrap();a.ingest_cpu_detail(d,t+Duration::from_secs(2));
        a.draw(&mut c,t+Duration::from_secs(2));assert!(screen(&c).chars().any(|ch|('\u{2801}'..='\u{28ff}').contains(&ch)));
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
        assert!(text.contains("SETTINGS") && text.contains("p1.exe") && text.contains("Saved in taskmon.ini"), "{text}");
        assert_eq!(a.layout.set.y, 2, "drawer starts immediately under its title");
        assert_eq!(a.layout.list_w, 120 - SETTINGS_WIDTH);
        assert!(text.lines().nth(1).unwrap().chars().skip(120 - SETTINGS_WIDTH).collect::<String>().contains("SETTINGS"));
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
        a.handle(Input::Enter, t); a.draw(&mut wide, t);
        assert!(!a.has_gpu() && pids(&a) == [1, 2] && screen(&wide).contains("Desactivada"));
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
    #[test] fn split_frames_send_each_area_apart_and_lose_nothing() {
        let t = Instant::now(); let mut a = App::new(Settings::default(), true); let (w, h) = (120, 30);
        let mut c = Canvas::new(w, h); let mut out = String::new();
        let rows = |s: &str| -> Vec<usize> { s.split("\x1b[").filter_map(|p| p.split_once('H')?.0.split_once(';')?.0.parse::<usize>().ok()).map(|y| y - 1).collect() };
        a.ingest(snapshot(1, 5.0, &[(1, Some(9.0), 1), (2, Some(5.0), 1)]), t);
        a.draw(&mut c, t); c.flush(&mut out);
        let y = panel_height(h) + 1;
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
        let p = Panel { x: 0, y: 0, w: 20, h: 9, title: "T", value: String::new(), note: String::new(), level: 0.0, ceiling: 100.0, colors: &NIGHT.cpu };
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
