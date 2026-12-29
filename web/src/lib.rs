//! Bridge between the terminal panel and the page. Uses the program's own src/tui.rs:
//! each frame returns the ANSI text a terminal would receive.
#[allow(dead_code)]
#[path = "../../src/model.rs"]
mod model;
#[allow(dead_code)]
#[path = "../../examples/simulation/mod.rs"]
mod simulation;
#[allow(dead_code)]
#[path = "../../src/module_api.rs"]
mod module_api;
#[allow(dead_code)]
#[path = "../../src/settings.rs"]
mod settings;
#[allow(dead_code)]
#[path = "../../src/tui.rs"]
mod tui;
mod battery;
use std::time::{Duration, Instant};
use settings::{Colors, Drawing, Lang, Settings};
use module_api::{Listing, Request};
use tui::{App, Canvas, Input, Look};

const WARM_UP: f64 = 30.0;
const BURST: f64 = 11.0;

pub struct Demo { app: App, canvas: Canvas, text: String, origin: Instant, time: f64, next_graph: f64, next_rows: f64, next_gpu: f64, sequence: u64, samples: u64, burst_at: f64, battery: Option<bool>, es: bool }
impl Demo {
    fn burst(&self, t: f64) -> f64 {
        let t = t - self.burst_at;
        if !(0.0..BURST).contains(&t) { return 0.0; }
        (t / 1.5).min(1.0) * ((BURST - t) / 2.0).min(1.0)
    }
    fn now(&self) -> Instant { self.origin + Duration::from_secs_f64(self.time) }
    fn advance(&mut self, t: f64) {
        self.time = t;
        let (now, burst) = (self.now(), self.burst(t));
        if t >= self.next_graph {
            let (cpu, memory) = simulation::global(t, burst);
            self.app.sample(Some(cpu), memory, now);
            self.app.ingest_cpu_detail(tui::CpuDetailView { name: "Demo processor".into(), logical: 14, physical: Some(12), sockets: Some(1), base_mhz: Some(1300), current_mhz: Some((1900.0 + 2300.0 * burst.max(0.15 * simulation::wave(t, 1.0))) as u32), uptime_secs: 93_784 + t as u64,
                usages: simulation::cores(t, burst), threads: Some(2894), handles: Some(121_508), l1_kb: Some(1128), l2_kb: Some(9216), l3_kb: Some(12_288) }, now);
            self.next_graph = t + tui::GRAPH_PERIOD.as_secs_f64();
        }
        if t >= self.next_rows {
            self.samples += 1;
            self.app.ingest(simulation::snapshot(t, burst, self.samples), now);
            self.show_module(t);
            self.next_rows = t + self.app.settings.interval as f64 / 1000.0;
        }
        if self.app.settings.gpu && t >= self.next_gpu {
            self.app.ingest_gpu(Some(simulation::gpu(t, burst)), now);
            self.next_gpu = t + 0.5;
        }
        // The only module is made up too. It is not there until someone asks for the list.
        for request in self.app.take_requests() {
            match request {
                Request::List => { self.battery.get_or_insert(false); self.app.set_listing(Listing::Ready { rejected: 0 }); }
                Request::Toggle(_) => self.battery = self.battery.map(|on| !on),
                Request::Remove(_) => self.battery = Some(false),
                _ => continue,
            }
            self.show_module(t);
        }
        self.app.draw(&mut self.canvas, now);
    }
    fn show_module(&mut self, t: f64) {
        self.sequence += 1;
        if let Some(on) = self.battery { self.app.set_modules(vec![battery::battery(t, self.sequence, self.es, on)], self.now()); }
    }
}

/// `style`: 0 braille, 1 blocks, 2 ASCII. The page releases the panel with `demo_free`.
#[no_mangle]
pub extern "C" fn demo_new(columns: usize, rows: usize, style: u32, spanish: u32) -> *mut Demo {
    // This target has no clock and Instant::now() fails: the page provides the time.
    // SAFETY: here Instant is a duration from a fixed origin, and all zeros is the zero duration.
    let zero: Instant = unsafe { std::mem::zeroed() };
    let settings = Settings { lang: if spanish == 0 { Lang::En } else { Lang::Es }, drawing: [Drawing::Auto, Drawing::Blocks, Drawing::Ascii][style.min(2) as usize], ..Settings::default() };
    let mut demo = Demo { app: App::new(settings, true), canvas: Canvas::new(columns, rows), text: String::new(),
        origin: zero + Duration::from_secs(3600), time: 0.0, next_graph: 0.0, next_rows: 0.0, next_gpu: 0.0, sequence: 0, samples: 0, burst_at: WARM_UP + 2.0, battery: None, es: spanish != 0 };
    // The page draws the labels, the corners and the icons, as the windows do.
    demo.app.set_look(Look::Own, false);
    demo.app.enable_cpu_detail();
    // Starts with a full graph.
    for i in 0..(WARM_UP * 15.0) as u32 { demo.advance(f64::from(i) / 15.0); }
    Box::into_raw(Box::new(demo))
}
/// # Safety
/// `demo` comes from `demo_new` and is not used again.
#[no_mangle]
pub unsafe extern "C" fn demo_free(demo: *mut Demo) { drop(Box::from_raw(demo)); }
/// # Safety
/// `demo` comes from `demo_new` and is still alive. Same for the other functions.
#[no_mangle]
pub unsafe extern "C" fn demo_resize(demo: *mut Demo, columns: usize, rows: usize) { (*demo).canvas = Canvas::new(columns, rows); }
/// Draws the instant `seconds` after the start and returns the length of the text.
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_frame(demo: *mut Demo, seconds: f64) -> usize {
    let demo = &mut *demo;
    demo.advance(WARM_UP + seconds.max(0.0));
    demo.canvas.flush(&mut demo.text);
    demo.text.len()
}
/// # Safety
/// See `demo_resize`. The text is valid until the next frame.
#[no_mangle]
pub unsafe extern "C" fn demo_text(demo: *const Demo) -> *const u8 { (*demo).text.as_ptr() }
/// The search is being typed, so every letter is text.
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_typing(demo: *const Demo) -> bool { (*demo).app.is_typing() }
/// Movement keys from 1 to 8, 9 to erase and Enter; the rest are characters.
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_key(demo: *mut Demo, code: u32) {
    let input = match code {
        1 => Input::Up, 2 => Input::Down, 3 => Input::PageUp, 4 => Input::PageDown, 5 => Input::Home, 6 => Input::End, 7 => Input::Left, 8 => Input::Right, 9 => Input::Backspace, 13 => Input::Enter, 27 => Input::Escape,
        _ => match char::from_u32(code) { Some(c) if (*demo).app.is_typing() || !matches!(c, 'q' | 'Q') => Input::Char(c), _ => return },
    };
    let now = (*demo).now();
    (*demo).app.handle(input, now);
}
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_wheel(demo: *mut Demo, steps: i32) { let now = (*demo).now(); (*demo).app.handle(Input::Wheel(steps), now); }
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_click(demo: *mut Demo, x: usize, y: usize) { let now = (*demo).now(); (*demo).app.handle(Input::Click(x, y), now); }
/// Website presets: one existing panel, no new instance or additional data source.
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_preset(demo: *mut Demo, preset: u32) {
    let demo = &mut *demo;
    let (colors, gpu) = match preset { 0 => (Colors::Windows, true), 1 => (Colors::Night, false), 2 => (Colors::Light, true), _ => return };
    demo.app.settings.colors = colors;
    if demo.app.settings.gpu != gpu {
        demo.app.handle(Input::Char('v'), demo.now());
        demo.next_gpu = demo.time;
    }
}
/// The detailed view of the battery monitor, for its own section of the page.
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_battery(demo: *mut Demo) {
    let demo = &mut *demo;
    demo.battery = Some(true);
    demo.show_module(demo.time);
    demo.app.handle(Input::Char('1'), demo.now());
}
/// Opens compiler.exe, which loads the CPU for a few seconds.
/// # Safety
/// See `demo_resize`.
#[no_mangle]
pub unsafe extern "C" fn demo_burst(demo: *mut Demo) { if (*demo).burst((*demo).time) == 0.0 { (*demo).burst_at = (*demo).time; } }
