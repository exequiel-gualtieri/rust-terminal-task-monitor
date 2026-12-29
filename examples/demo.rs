//! Tour of the interface with made-up processes. Works on any system.
//!
//! `cargo run --example demo` plays it in the terminal (110x30 or larger).
//! `cargo run --example demo -- frames.txt` saves the frames for tools/make_gif.py.
#[allow(dead_code)]
#[path = "../src/model.rs"]
mod model;
#[allow(dead_code)]
#[path = "../src/module_api.rs"]
mod module_api;
#[allow(dead_code)]
#[path = "../src/settings.rs"]
mod settings;
#[allow(dead_code)]
#[path = "../src/tui.rs"]
mod tui;
mod simulation;
use simulation::{global, gpu, snapshot};
use std::io::Write;
use std::time::{Duration, Instant};
use tui::{App, Canvas, Input};

const WIDTH: usize = 110;
const HEIGHT: usize = 30;
const FPS: u64 = 30;
const WARM_UP: u64 = 30; // seconds beforehand, to start with a full graph
const LENGTH: u64 = 21;
/// Load of the process that appears halfway through.
fn burst(t: f64) -> f64 {
    let t = t - WARM_UP as f64;
    if !(3.0..13.0).contains(&t) { return 0.0; }
    ((t - 3.0) / 1.5).min(1.0) * ((13.0 - t) / 2.0).min(1.0)
}

fn main() -> std::io::Result<()> {
    let file = std::env::args().nth(1);
    let mut out: Box<dyn Write> = match &file {
        Some(path) => Box::new(std::io::BufWriter::new(std::fs::File::create(path)?)),
        None => Box::new(std::io::stdout()),
    };
    if file.is_none() { write!(out, "\x1b[?1049h\x1b[?25l\x1b[2J")?; }
    let (mut app, mut canvas, mut text) = (App::new(settings::Settings::default(), true), Canvas::new(WIDTH, HEIGHT), String::new());
    // The images show the panel with the program's font, which another terminal may not have.
    if file.is_some() { app.set_look(tui::Look::Own, false); }
    app.enable_cpu_detail();
    // Second of the tour, key and repetitions.
    let mut script = vec![(5.0, Input::Down, 3), (7.0, Input::Char('g'), 1), (8.4, Input::Char('m'), 1), (9.4, Input::Wheel(2), 1), (10.2, Input::Home, 1),
        (10.8, Input::Char('c'), 1), (11.6, Input::Char('i'), 1), (14.6, Input::Char('i'), 1),
        (15.4, Input::Char('s'), 1), (15.9, Input::Down, 1), (16.4, Input::Right, 1), (17.3, Input::Right, 1), (18.2, Input::Right, 1), (19.1, Input::Right, 1), (20.0, Input::Right, 1), (20.6, Input::Char('s'), 1)];
    let start = Instant::now();
    for frame in 0..(WARM_UP + LENGTH) * FPS {
        let t = frame as f64 / FPS as f64;
        let now = start + Duration::from_secs_f64(t);
        let (cpu, memory) = global(t, burst(t));
        if frame % FPS == 0 {
            app.ingest(snapshot(t, burst(t), frame / FPS + 1), now);
        }
        if frame % (FPS / 2) == 0 { app.ingest_gpu(Some(gpu(t, burst(t))), now); }
        if frame % 8 == 0 {
            app.sample(Some(cpu), memory, now);
            app.ingest_cpu_detail(tui::CpuDetailView { name: "Demo processor".into(), logical: 14, physical: Some(12), sockets: Some(1), base_mhz: Some(1300), current_mhz: Some((1900.0 + 2300.0 * burst(t).max(0.15 * simulation::wave(t, 1.0))) as u32), uptime_secs: 93_784 + t as u64,
                usages: simulation::cores(t, burst(t)), threads: Some(2894), handles: Some(121_508), l1_kb: Some(1128), l2_kb: Some(9216), l3_kb: Some(12_288) }, now);
        }
        while script.first().is_some_and(|s| t - WARM_UP as f64 >= s.0) {
            let (_, input, times) = script.remove(0);
            for _ in 0..times { app.handle(input, now); }
        }
        app.draw(&mut canvas, now);
        if frame < WARM_UP * FPS { continue; }
        if file.is_some() && frame % 2 == 1 { continue; } // the file runs at 15 frames per second
        canvas.flush(&mut text);
        out.write_all(text.as_bytes())?;
        if file.is_some() { out.write_all(b"\x1e")?; } else { out.flush()?; std::thread::sleep(Duration::from_millis(1000 / FPS)); }
    }
    if file.is_none() { write!(out, "\x1b[0m\x1b[?25h\x1b[?1049l")?; }
    out.flush()
}
