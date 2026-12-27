//! Terminal panel: state, animation and drawing. Never touches Windows; it only produces ANSI text.
use crate::model::{GpuSample, Snapshot};
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write;
use std::time::{Duration, Instant};

type Rgb = (u8, u8, u8);
const BG: Rgb = (13, 18, 28);
const PANEL: Rgb = (19, 27, 41);
const LINE: Rgb = (48, 66, 92);
const TEXT: Rgb = (226, 234, 246);
const MUTED: Rgb = (134, 152, 178);
const ACCENT: Rgb = (110, 190, 255);
const SELECTED: Rgb = (36, 62, 98);
const FRESH: Rgb = (110, 240, 160);
const CPU_RAMP: [Rgb; 3] = [(52, 211, 153), (250, 204, 21), (248, 88, 88)];
const GPU_RAMP: [Rgb; 3] = [(222, 110, 44), (255, 176, 58), (255, 236, 150)];
const RAM_RAMP: [Rgb; 3] = [(56, 139, 253), (139, 120, 250), (236, 100, 200)];

/// Graphs run slightly behind, so they always interpolate between two real samples.
const GRAPH_DELAY: f64 = 0.32;
/// How often overall CPU and RAM are read for the graphs.
pub const GRAPH_PERIOD: Duration = Duration::from_millis(250);
/// Seconds per column of dots; each cell has two. Changed with + and -.
const ZOOM: [f64; 4] = [0.0625, 0.125, 0.25, 0.5];
const HISTORY: usize = 4096;
const SCROLL_HOLD: Duration = Duration::from_millis(1500);
const FRESH_SECS: f64 = 3.0;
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
pub struct Canvas { pub width: usize, pub height: usize, cells: Vec<Cell>, sent: Vec<Cell> }
impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        let blank = Cell { ch: ' ', fg: TEXT, bg: BG };
        Self { width, height, cells: vec![blank; width * height], sent: Vec::new() }
    }
    fn clear(&mut self) { self.cells.fill(Cell { ch: ' ', fg: TEXT, bg: BG }); }
    fn put(&mut self, x: usize, y: usize, ch: char, fg: Rgb, bg: Rgb) {
        // Invisible color changes are not worth sending the cell again.
        let q = |c: Rgb| (c.0 / 6 * 6 + 1, c.1 / 6 * 6 + 1, c.2 / 6 * 6 + 1);
        let (fg, bg) = (q(fg), q(bg));
        if x < self.width && y < self.height { self.cells[y * self.width + x] = Cell { ch, fg, bg }; }
    }
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, bg: Rgb) {
        for j in y..y + h { for i in x..x + w { self.put(i, j, ' ', TEXT, bg); } }
    }
    /// Writes at most `max` columns and keeps the existing background.
    fn text(&mut self, x: usize, y: usize, max: usize, s: &str, fg: Rgb) {
        for (i, ch) in s.chars().take(max).enumerate() {
            if x + i < self.width && y < self.height {
                let cell = &mut self.cells[y * self.width + x + i];
                cell.fg = fg;
                // Double-width characters would break the row.
                cell.ch = if ch.is_control() || ch >= '\u{1100}' && !('\u{2000}'..'\u{2700}').contains(&ch) { '?' } else { ch };
            }
        }
    }
    fn text_right(&mut self, right: usize, y: usize, max: usize, s: &str, fg: Rgb) {
        let n = s.chars().count().min(max);
        self.text(right.saturating_sub(n), y, n, s, fg);
    }
    pub fn flush(&mut self, out: &mut String) {
        out.clear();
        let full = self.sent.len() != self.cells.len();
        let (mut colors, mut cursor) = (None, None);
        for (i, cell) in self.cells.iter().enumerate() {
            if !full && self.sent[i] == *cell { continue; }
            let (x, y) = (i % self.width, i / self.width);
            if out.is_empty() { out.push_str("\x1b[?2026h"); } // atomic frame where supported
            if cursor != Some((x, y)) { let _ = write!(out, "\x1b[{};{}H", y + 1, x + 1); }
            if colors != Some((cell.fg, cell.bg)) {
                let (f, b) = (cell.fg, cell.bg);
                let _ = write!(out, "\x1b[38;2;{};{};{};48;2;{};{};{}m", f.0, f.1, f.2, b.0, b.1, b.2);
                colors = Some((f, b));
            }
            out.push(cell.ch);
            cursor = Some((x + 1, y));
        }
        if !out.is_empty() { out.push_str("\x1b[?2026l"); }
        self.sent.clone_from(&self.cells);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input { Up, Down, PageUp, PageDown, Home, End, Char(char), Wheel(i32), Click(usize, usize), Quit }

/// Interface language. Switched with L.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang { En, Es }

/// Fine: braille, 2x4 dots per cell. Blocks: 1x2 pixels with blended color. Ascii: plain characters.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Style { Fine, Blocks, Ascii }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort { Name, Pid, Cpu, Gpu, Ram }

struct Row {
    pid: u32, name: String, cpu: Option<f64>, gpu: f64, ram: Option<u64>, readable: bool,
    shown_cpu: f64, shown_gpu: f64, shown_ram: f64, born: Option<Instant>,
}

/// Position of each area in the last frame, to translate clicks.
#[derive(Default, Clone, Copy)]
struct Layout { list_y: usize, list_h: usize, pid_x: usize, cpu_x: usize, gpu_x: usize, ram_x: usize }

/// Graphics card. Without one, its panel and column are not drawn.
#[derive(PartialEq)]
enum Gpu { Waiting, Missing, Ready(GpuSample) }

pub struct App {
    rows: Vec<Row>,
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
    style: Style,
    lang: Lang,
    zoom: usize,
    epoch: Option<Instant>,
    pub stopped: bool,
    layout: Layout,
    last_tick: Option<Instant>,
}
impl App {
    /// `fine`: the terminal can draw braille.
    pub fn new(ascii: bool, fine: bool, lang: Lang) -> Self {
        Self { rows: Vec::new(), cpu: VecDeque::new(), ram: VecDeque::new(), gpu: VecDeque::new(), card: Gpu::Waiting, gpu_delay: 0.65,
            target_cpu: 0.0, target_gpu: 0.0, target_ram: 0.0, shown_cpu: 0.0, shown_gpu: 0.0, shown_ram: 0.0, cpu_ceiling: 20.0, gpu_ceiling: 20.0, memory: None, sequence: 0, sample_ms: 0.0, partial: 0, truncated: false, incomplete: false,
            last_sample: None, sort: Sort::Cpu, descending: true, selected: None, top: 0, shown_top: 0.0,
            last_scroll: None, paused: None, graph_clock: None,
            style: if ascii { Style::Ascii } else if fine { Style::Fine } else { Style::Blocks }, lang, zoom: 1, epoch: None, stopped: false, layout: Layout::default(), last_tick: None }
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
            (place, Row { pid: r.pid, name: r.name, cpu: r.cpu, gpu, ram: r.ram, readable: r.cpu_readable, shown_cpu, shown_gpu, shown_ram, born })
        }).collect();
        // While the list is scrolling, each process keeps its place.
        let hold = self.last_scroll.is_some_and(|t| now.saturating_duration_since(t) < SCROLL_HOLD);
        if hold { rows.sort_by_key(|(place, _)| *place); }
        self.rows = rows.into_iter().map(|(_, r)| r).collect();
        if !hold { self.sort_rows(); }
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
        if self.paused.is_some() { return; }
        let Some(sample) = sample else {
            self.card = Gpu::Missing;
            if self.sort == Sort::Gpu { self.set_sort(Sort::Cpu); }
            return;
        };
        if let Some(v) = sample.total {
            self.target_gpu = v;
            if let Some((last, _)) = self.gpu.back() {
                self.gpu_delay = self.gpu_delay.max(now.saturating_duration_since(*last).as_secs_f64() + 0.15).min(6.0);
            }
            push(&mut self.gpu, now, v);
        }
        self.card = Gpu::Ready(sample);
        for r in &mut self.rows { r.gpu = gpu_of(&self.card, r.pid); }
    }

    fn tr(&self, en: &'static str, es: &'static str) -> &'static str { if self.lang == Lang::En { en } else { es } }

    fn sort_rows(&mut self) {
        let (sort, descending) = (self.sort, self.descending);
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
            }.then_with(|| a.pid.cmp(&b.pid))
        });
    }
    fn set_sort(&mut self, sort: Sort) {
        if self.sort == sort { self.descending = !self.descending; }
        else { self.sort = sort; self.descending = matches!(sort, Sort::Cpu | Sort::Gpu | Sort::Ram); }
        self.last_scroll = None;
        self.top = 0;
        self.sort_rows();
    }
    fn selected_index(&self) -> Option<usize> {
        let (pid, name) = self.selected.as_ref()?;
        self.rows.iter().position(|r| r.pid == *pid && r.name == *name)
    }
    fn select(&mut self, index: usize) {
        if let Some(r) = self.rows.get(index) { self.selected = Some((r.pid, r.name.clone())); }
    }
    fn step(&mut self, delta: isize) {
        if self.rows.is_empty() { return; }
        let last = self.rows.len() - 1;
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
        let page = self.layout.list_h.max(1) as isize;
        let moves = matches!(input, Input::Up | Input::Down | Input::PageUp | Input::PageDown | Input::Home | Input::End | Input::Wheel(_));
        match input {
            Input::Quit | Input::Char('q' | 'Q') => return false,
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
            Input::Char('a' | 'A') => self.style = if self.style == Style::Ascii { Style::Fine } else { Style::Ascii },
            Input::Char('g' | 'G') => if self.card != Gpu::Missing { self.set_sort(Sort::Gpu) },
            Input::Char('d' | 'D') => self.style = if self.style == Style::Fine { Style::Blocks } else { Style::Fine },
            Input::Char('l' | 'L') => self.lang = if self.lang == Lang::En { Lang::Es } else { Lang::En },
            Input::Char('+') => self.zoom = self.zoom.saturating_sub(1),
            Input::Char('-') => self.zoom = (self.zoom + 1).min(ZOOM.len() - 1),
            Input::Char(' ') => match self.paused.take() {
                Some(since) => {
                    // History moves forward by the length of the pause: no gap, no jump.
                    let gap = now.saturating_duration_since(since);
                    for (t, _) in self.cpu.iter_mut().chain(self.gpu.iter_mut()).chain(self.ram.iter_mut()) { *t += gap; }
                }
                None => self.paused = Some(now),
            },
            Input::Char(_) => {}
            Input::Click(x, y) => {
                let l = self.layout;
                if l.list_h == 0 { return true; }
                if y + 1 == l.list_y {
                    self.set_sort(if x < l.pid_x { Sort::Name } else if x < l.cpu_x { Sort::Pid } else if x < l.gpu_x { Sort::Cpu } else if x < l.ram_x { Sort::Gpu } else { Sort::Ram });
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
        let ease = |shown: &mut f64, target: f64, speed: f64| {
            *shown += (target - *shown) * (1.0 - (-dt * speed).exp());
        };
        ease(&mut self.shown_cpu, self.target_cpu, 6.0);
        ease(&mut self.shown_gpu, self.target_gpu, 6.0);
        ease(&mut self.shown_ram, self.target_ram, 6.0);
        for r in &mut self.rows {
            ease(&mut r.shown_cpu, r.cpu.unwrap_or(0.0), 6.0);
            ease(&mut r.shown_gpu, r.gpu, 6.0);
            ease(&mut r.shown_ram, r.ram.unwrap_or(0) as f64, 6.0);
        }
        self.top = self.top.min(self.rows.len().saturating_sub(self.layout.list_h));
        ease(&mut self.shown_top, self.top as f64, 16.0);
        if (self.shown_top - self.top as f64).abs() < 0.3 { self.shown_top = self.top as f64; }
    }

    pub fn draw(&mut self, c: &mut Canvas, now: Instant) {
        self.tick(now);
        c.clear();
        let (w, h) = (c.width, c.height);
        if w < MIN_WIDTH || h < MIN_HEIGHT {
            self.layout = Layout::default();
            c.text(0, 0, w, &format!("{} ({MIN_WIDTH}x{MIN_HEIGHT})", self.tr("Enlarge the window", "Agranda la ventana")), TEXT);
            return;
        }
        self.draw_title(c, now);
        let panel_h = if h >= 18 { (h * 2 / 5).clamp(6, 20) } else { 3 };
        let has_gpu = self.card != Gpu::Missing;
        let panels = if has_gpu { 3 } else { 2 };
        let width = (w - 1 - panels) / panels;
        // Graphs advance at half the pace of the bars: less traffic, no visible difference.
        if self.graph_clock.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(60)) { self.graph_clock = Some(now); }
        let clock = self.paused.unwrap_or(self.graph_clock.unwrap_or(now));
        let epoch = *self.epoch.get_or_insert(now);
        let dot = ZOOM[self.zoom];
        let plot = |delay: f64| Plot { style: self.style, clock, epoch, dot, delay };
        let seconds = width as f64 * 2.0 * dot;
        // The scale follows the highest visible peak.
        let ceiling = |shown: &mut f64, history: &VecDeque<(Instant, f64)>, delay: f64| {
            let target = (visible_peak(history, clock, delay + seconds) * 1.25).clamp(10.0, 100.0);
            *shown += (target - *shown) * 0.08;
        };
        ceiling(&mut self.cpu_ceiling, &self.cpu, GRAPH_DELAY);
        ceiling(&mut self.gpu_ceiling, &self.gpu, self.gpu_delay);
        let gib = |(used, total): (u64, u64)| format!("{:.1} {} {:.1} GiB", used as f64 / 1073741824.0, self.tr("of", "de"), total as f64 / 1073741824.0);
        // The last panel takes the columns left over.
        let place = |i: usize| { let x = 1 + i * (width + 1); (x, if i + 1 == panels { w - 1 - x } else { width }) };
        let (x, pw) = place(0);
        Panel { x, y: 1, w: pw, h: panel_h, title: "CPU", value: format!("{:.1}%", self.shown_cpu),
            note: format!("0-{:.0}% | {:.0} s", self.cpu_ceiling, (pw - 4) as f64 * 2.0 * dot), level: self.shown_cpu, ceiling: self.cpu_ceiling, colors: &CPU_RAMP }
            .draw(c, &self.cpu, plot(GRAPH_DELAY));
        if has_gpu {
            let (x, pw) = place(1);
            let memory = if let Gpu::Ready(s) = &self.card { s.memory } else { None };
            Panel { x, y: 1, w: pw, h: panel_h, title: "GPU", value: if self.gpu.is_empty() { "...".into() } else { format!("{:.1}%", self.shown_gpu) },
                note: memory.map_or(String::new(), gib), level: self.shown_gpu, ceiling: self.gpu_ceiling, colors: &GPU_RAMP }
                .draw(c, &self.gpu, plot(self.gpu_delay));
        }
        let (x, pw) = place(panels - 1);
        Panel { x, y: 1, w: pw, h: panel_h, title: "RAM", value: format!("{:.1}%", self.shown_ram),
            note: self.memory.map_or(self.tr("N/A", "N/D").into(), gib), level: self.shown_ram, ceiling: 100.0, colors: &RAM_RAMP }
            .draw(c, &self.ram, plot(GRAPH_DELAY));
        self.draw_table(c, now, panel_h + 1);
        let keys = [(if self.style == Style::Ascii { self.tr("Arrows", "Flechas") } else { "↑↓" }, self.tr("move", "mover")), ("C", "CPU"), ("G", if has_gpu { "GPU" } else { "" }), ("M", "RAM"),
            ("P", "PID"), ("N", self.tr("name", "nombre")), ("Q", self.tr("quit", "salir")), ("D", self.tr("detail", "detalle")),
            ("+/-", self.tr("time", "tiempo")), (self.tr("Space", "Espacio"), self.tr("pause", "pausa")), ("A", "ASCII"), ("L", self.tr("español", "English"))];
        let mut x = 1;
        for (key, what) in keys.into_iter().filter(|k| !k.1.is_empty()) {
            let need = key.chars().count() + what.chars().count() + 3;
            if x + need > w { break; }
            c.text(x, h - 1, w, key, ACCENT);
            c.text(x + key.chars().count() + 1, h - 1, w, what, MUTED);
            x += need;
        }
    }

    fn draw_title(&self, c: &mut Canvas, now: Instant) {
        let w = c.width;
        let ascii = self.style == Style::Ascii;
        c.text(1, 0, w, "RUST TERMINAL TASK MONITOR", TEXT);
        if w >= 90 { c.text(28, 0, w, self.tr("read-only", "solo lectura"), MUTED); }
        let (label, color) = if self.stopped { (self.tr("SAMPLING STOPPED", "CAPTURA DETENIDA").to_string(), CPU_RAMP[2]) }
        else if self.paused.is_some() { (self.tr("PAUSED", "EN PAUSA").to_string(), CPU_RAMP[1]) }
        else {
            // Heartbeat: lights up with each sample and fades.
            let age = self.last_sample.map_or(9.0, |t| now.saturating_duration_since(t).as_secs_f64());
            let mark = if ascii { '*' } else { '●' };
            c.put(w - 2, 0, mark, mix(FRESH, LINE, age * 1.3), BG);
            let extra = if self.incomplete { self.tr(" | incomplete", " | incompleta") } else { "" };
            (format!("{} {} | {:.1} ms{extra}", self.tr("sample", "muestra"), self.sequence, self.sample_ms), MUTED)
        };
        c.text_right(w - 3, 0, w.saturating_sub(32), &label, color);
    }

    fn draw_table(&mut self, c: &mut Canvas, now: Instant, y: usize) {
        let w = c.width;
        let ascii = self.style == Style::Ascii;
        let list_h = c.height - y - 2;
        // Bars take what is left after the name and numbers.
        let has_gpu = self.card != Gpu::Missing;
        let bar = if has_gpu { (w.saturating_sub(62) / 4).min(22) } else { (w.saturating_sub(58) / 3).min(26) };
        let ram_x = w - 2 - (bar + 11);
        let gpu_x = if has_gpu { ram_x - (bar + 9) } else { ram_x };
        let cpu_x = gpu_x - (bar + 9);
        let pid_x = cpu_x - 8;
        self.layout = Layout { list_y: y + 1, list_h, pid_x, cpu_x, gpu_x, ram_x };
        c.fill(1, y, w - 2, 1, PANEL);
        let arrow = match (ascii, self.descending) { (true, true) => "v", (true, false) => "^", (false, true) => "▼", (false, false) => "▲" };
        let title = |sort: Sort, name: &str| if self.sort == sort { (format!("{name} {arrow}"), ACCENT) } else { (name.to_string(), MUTED) };
        let count = format!("{} ({}{})", self.tr("PROCESS", "PROCESO"), self.rows.len(), if self.truncated { "+" } else { "" });
        let (s, color) = title(Sort::Name, &count);
        c.text(2, y, pid_x - 3, &s, color);
        for (sort, name, right) in [(Sort::Pid, "PID", cpu_x - 1), (Sort::Cpu, "CPU", gpu_x - 1), (Sort::Gpu, "GPU", ram_x - 1), (Sort::Ram, "RAM MiB", w - 2)] {
            if sort == Sort::Gpu && !has_gpu { continue; }
            let (s, color) = title(sort, name);
            c.text_right(right, y, 12, &s, color);
        }
        let max_ram = self.rows.iter().map(|r| r.shown_ram).fold(1.0, f64::max);
        let max_cpu = self.rows.iter().map(|r| r.shown_cpu).fold(5.0, f64::max);
        let max_gpu = self.rows.iter().map(|r| r.shown_gpu).fold(5.0, f64::max);
        let selected = self.selected_index();
        let missing = self.tr("N/A", "N/D");
        let first = self.shown_top.round() as usize;
        for (line, (i, r)) in self.rows.iter().enumerate().skip(first).take(list_h).enumerate() {
            let y = y + 1 + line;
            let bg = if selected == Some(i) { SELECTED } else if i % 2 == 0 { BG } else { mix(BG, PANEL, 0.6) };
            c.fill(1, y, w - 2, 1, bg);
            let age = r.born.map_or(FRESH_SECS, |t| now.saturating_duration_since(t).as_secs_f64());
            c.text(2, y, pid_x - 3, &r.name, mix(FRESH, TEXT, age / FRESH_SECS));
            c.text_right(cpu_x - 1, y, 7, &r.pid.to_string(), MUTED);
            let heat = ramp(&CPU_RAMP, r.shown_cpu / 50.0);
            match r.cpu {
                Some(_) => {
                    draw_bar(c, cpu_x, y, bar, r.shown_cpu / max_cpu, |_| heat, bg, ascii);
                    let color = if r.shown_cpu < 0.05 { MUTED } else { mix(TEXT, heat, 0.6) };
                    c.text_right(gpu_x - 1, y, 7, &format!("{:.1}%", r.shown_cpu), color);
                }
                None => c.text_right(gpu_x - 1, y, 7, if r.readable { "..." } else { missing }, MUTED),
            }
            if has_gpu {
                let heat = ramp(&GPU_RAMP, r.shown_gpu / 50.0);
                draw_bar(c, gpu_x, y, bar, r.shown_gpu / max_gpu, |_| heat, bg, ascii);
                let color = if r.shown_gpu < 0.05 { MUTED } else { mix(TEXT, heat, 0.6) };
                c.text_right(ram_x - 1, y, 7, &if self.gpu.is_empty() { "...".into() } else { format!("{:.1}%", r.shown_gpu) }, color);
            }
            match r.ram {
                Some(_) => {
                    draw_bar(c, ram_x, y, bar, r.shown_ram / max_ram, |t| ramp(&RAM_RAMP, t * 0.8), bg, ascii);
                    c.text_right(w - 2, y, 9, &format!("{:.1}", r.shown_ram / 1048576.0), TEXT);
                }
                None => c.text_right(w - 2, y, 9, missing, MUTED),
            }
        }
        if self.rows.len() > list_h && list_h > 0 {
            let size = (list_h * list_h / self.rows.len()).max(1);
            let travel = (self.rows.len() - list_h) as f64;
            let at = ((list_h - size) as f64 * (self.shown_top / travel).min(1.0)).round() as usize;
            for i in 0..list_h {
                let on = (at..at + size).contains(&i);
                if ascii { c.put(w - 1, y + 1 + i, if on { '#' } else { '|' }, if on { ACCENT } else { LINE }, BG); }
                else { c.put(w - 1, y + 1 + i, ' ', TEXT, if on { mix(LINE, ACCENT, 0.5) } else { PANEL }); }
            }
        } else if self.rows.is_empty() {
            c.text(2, y + 1, w, self.tr("Taking the first sample...", "Tomando la primera muestra..."), MUTED);
        }
    }
}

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
fn draw_bar(c: &mut Canvas, x: usize, y: usize, w: usize, level: f64, color: impl Fn(f64) -> Rgb, bg: Rgb, ascii: bool) {
    let filled = level.clamp(0.0, 1.0) * w as f64;
    for i in 0..w {
        let part = (filled - i as f64).clamp(0.0, 1.0);
        let on = color(i as f64 / w.max(1) as f64);
        if ascii {
            let ch = if part >= 0.75 { '#' } else if part >= 0.25 { '=' } else { '.' };
            c.put(x + i, y, ch, if part >= 0.25 { on } else { LINE }, bg);
        } else {
            c.put(x + i, y, ' ', TEXT, mix(mix(bg, LINE, 0.35), on, part * 0.85));
        }
    }
}

struct Panel<'a> { x: usize, y: usize, w: usize, h: usize, title: &'a str, value: String, note: String, level: f64, ceiling: f64, colors: &'a [Rgb; 3] }
impl Panel<'_> {
    fn draw(&self, c: &mut Canvas, history: &VecDeque<(Instant, f64)>, plot: Plot) {
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let ascii = plot.style == Style::Ascii;
        let [tl, tr, bl, br, across, down] = if ascii { ['+', '+', '+', '+', '-', '|'] } else { ['┌', '┐', '└', '┘', '─', '│'] };
        c.fill(x, y, w, h, PANEL);
        for i in 1..w - 1 { c.put(x + i, y, across, LINE, PANEL); c.put(x + i, y + h - 1, across, LINE, PANEL); }
        for j in 1..h - 1 { c.put(x, y + j, down, LINE, PANEL); c.put(x + w - 1, y + j, down, LINE, PANEL); }
        for (cx, cy, ch) in [(x, y, tl), (x + w - 1, y, tr), (x, y + h - 1, bl), (x + w - 1, y + h - 1, br)] { c.put(cx, cy, ch, LINE, PANEL); }
        c.text(x + 2, y, w, &format!(" {} ", self.title), MUTED);
        let color = ramp(self.colors, self.level / 100.0);
        c.text(x + 7, y, w, &format!("{} ", self.value), mix(TEXT, color, 0.7));
        // The note is left out when it does not fit whole.
        let (used, need) = (7 + self.value.chars().count() + 1, self.note.chars().count() + 2);
        if need > 2 && used + need + 2 <= w { c.text_right(x + w - 2, y, need, &format!(" {} ", self.note), MUTED); }
        draw_bar(c, x + 2, y + h - 2, w - 4, self.level / 100.0, |t| ramp(self.colors, t), PANEL, ascii);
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
                (cover, mix(PANEL, ramp(self.colors, (p + 1.0) / height * self.ceiling / 100.0), cover * edge))
            };
            for j in 0..rows {
                let base = (rows - 1 - j) * 2;
                let ((low, low_color), (high, high_color)) = (pixel(base), pixel(base + 1));
                if ascii {
                    let ramp_chars = [' ', '.', ':', '=', '#'];
                    let k = ((low + high) * 2.0).round() as usize;
                    c.put(x + 2 + i, y + 1 + j, ramp_chars[k], ramp(self.colors, (base as f64 + 1.0) / height * self.ceiling / 100.0), PANEL);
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
        // Bits of each column of dots, from bottom to top.
        const DOTS: [[u32; 4]; 2] = [[0x40, 0x04, 0x02, 0x01], [0x80, 0x20, 0x10, 0x08]];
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
                let bg = if full { mix(PANEL, color, light * 0.1) } else { PANEL };
                c.put(self.x + 2 + i, self.y + 1 + j, char::from_u32(0x2800 + bits).unwrap_or(' '), mix(PANEL, color, light), bg);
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
        let t = Instant::now(); let mut a = App::new(false, true, Lang::En);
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
        let t = Instant::now(); let mut a = App::new(false, true, Lang::En); let mut c = Canvas::new(120, 30);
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
    #[test] fn holds_place_while_scrolling_and_follows_selection() {
        let t = Instant::now(); let mut a = App::new(false, true, Lang::En); let mut c = Canvas::new(100, 30);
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
    #[test] fn idle_frames_send_nothing_and_any_size_is_safe() {
        let t = Instant::now(); let mut a = App::new(false, true, Lang::En); let mut out = String::new();
        let rows: Vec<_> = (1..400).map(|i| (i, Some(f64::from(i) / 40.0), u64::from(i))).collect();
        a.ingest(snapshot(1, 50.0, &rows), t);
        for i in 0..240 { a.sample(Some(f64::from(i % 100)), Some((u64::from(i as u8), 255)), after(t, i as u64 * 250)); }
        for (style, card) in [Style::Fine, Style::Blocks, Style::Ascii].into_iter().flat_map(|s| [(s, None), (s, gpu(40.0, &[(5, 40.0)]))]) {
            a.style = style;
            a.ingest_gpu(card, after(t, 60_000));
            for (w, h) in [(1, 1), (56, 12), (57, 17), (80, 25), (120, 30), (400, 120)] {
                let mut c = Canvas::new(w, h);
                for ms in [0, 500, 3000] { a.draw(&mut c, after(t, ms)); c.flush(&mut out); }
                for i in [Input::End, Input::PageUp, Input::Wheel(-200), Input::Wheel(500), Input::Click(w, h), Input::Click(3, 6), Input::Home] {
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
        let p = Panel { x: 0, y: 0, w: 20, h: 9, title: "T", value: String::new(), note: String::new(), level: 0.0, ceiling: 100.0, colors: &CPU_RAMP };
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
