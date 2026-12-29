//! Template of a module: a separate program that prints lines, and dotop draws them.
//! It uses every hook. The format is explained in docs/modules.md.
//!
//! To try it, copy the program to a folder as `taskmon-module-hello.exe` and run
//! `dotop --local-modules FOLDER`.
use std::io::{self, Write};
use std::time::{Duration, Instant};

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let spanish = after("--lang").is_some_and(|l| l == "es");
    let host = after("--host").cloned().unwrap_or_default();
    let tr = |en: &'static str, es: &'static str| if spanish { es } else { en };
    // Settings chosen by the user, as `--option speed=fast`. Without it, the first value of the option.
    let fast = args.windows(2).any(|a| a[0] == "--option" && a[1] == "speed=fast");
    let mut out = io::stdout().lock();
    writeln!(out, "TASKMON/2 hello")?;
    match (args.first().map(String::as_str), args.get(1).map(String::as_str)) {
        // An action is a separate run: it does one thing, says how it went and ends.
        (Some("do"), Some("greet")) => return writeln!(out, "note {}", tr("Hello from the module", "Hola desde el módulo")),
        // Turned off or removed: the place to undo what outlives dotop. Only called because of `undo` below.
        (Some("off"), _) => return writeln!(out, "note {}", tr("Everything undone", "Todo deshecho")),
        (Some("do"), _) => std::process::exit(2),
        _ => {}
    }
    writeln!(out, "name Hello|Hola")?;
    writeln!(out, "about Example that uses every hook|Ejemplo que usa todos los enganches")?;
    writeln!(out, "option speed {}|slow={}|fast={}", tr("Speed", "Velocidad"), tr("Slow", "Lenta"), tr("Fast", "Rápida"))?;
    writeln!(out, "action greet {}", tr("Say hello", "Saludar"))?;
    writeln!(out, "detail cpu {}", tr("hello", "hola"))?;
    writeln!(out, "theme sea Sea|Mar|0a1a24,102836,245468,e0f4fa,86aebc,5fd4e6,1c4a5e,9af0c0,2a9d8f,e9c46a,e76f51,2a7f9e,46b3d2,a4e3f4,3a6ea5,5a8fd0,9fc2f0")?;
    // The value of its own graph in large characters. Three rows of dots are enough for an example.
    for (ch, drawing) in "0123456789%".chars().zip(["###/#.#/###", "##./.#./###", "##./.#./.##", "###/.##/###", "#.#/###/..#", ".##/.#./##.", "#../###/###", "###/..#/..#", ".##/###/##.", "###/###/..#", "#.#/.#./#.#"]) {
        writeln!(out, "glyph 0 {ch} {drawing}")?;
    }
    // The same dot by dot, for the windows that keep drawings: here a cell for each digit, with the seven lines of a calculator.
    // They are top, upper left, upper right, middle, lower left, lower right and bottom.
    for (ch, lines) in "0123456789".chars().zip(["1110111", "0010010", "1011101", "1011011", "0111010", "1101011", "1101111", "1010010", "1111111", "1111011"]) {
        let on = |i: usize| lines.as_bytes()[i] == b'1';
        let cell: String = (0..32).map(|y| {
            let across = matches!((y, on(0), on(3), on(6)), (2..=5, true, ..) | (14..=17, _, true, _) | (26..=29, _, _, true));
            let (left, right) = match y { 2..=15 => (on(1), on(2)), 16..=29 => (on(4), on(5)), _ => (false, false) };
            format!("{:04x}", if across { 0x3ffc } else { 0 } | if left { 0x3c00 } else { 0 } | if right { 0x003c } else { 0 })
        }).collect();
        writeln!(out, "tile n{ch} {cell}\nfigure 0 {ch} n{ch}")?;
    }
    writeln!(out, "large modules")?;
    writeln!(out, "undo")?;
    // Its own icon, a face of 12 of 12 dots: three digits per row.
    writeln!(out, "drawing face 1f83fc7fe666e67ffffffdfbef770e3fc1f8")?;
    writeln!(out, "symbol @face")?;
    writeln!(out, "column {}", tr("Hello", "Hola"))?;
    writeln!(out, "cell {host} {}|1", tr("it is me", "soy yo"))?;
    writeln!(out, "show")?;
    out.flush()?;
    // dotop closes the input to say goodbye. This is the place to undo anything the module did.
    std::thread::spawn(|| { let _ = io::copy(&mut io::stdin(), &mut io::sink()); std::process::exit(0); });
    let start = Instant::now();
    loop {
        let t = start.elapsed().as_secs_f64() * if fast { 3.0 } else { 1.0 };
        writeln!(out, "data 0 {}|{t:.0} s", tr("Running", "En marcha"))?;
        writeln!(out, "data 1 {}|{:.0}%|{:.0}", tr("Wave", "Onda"), 50.0 + 50.0 * t.sin(), 50.0 + 50.0 * t.sin())?;
        writeln!(out, "graph 0 {}|{:.0}%|{:.0}|{}|7ad1c4", tr("Tide", "Marea"), 50.0 + 40.0 * (t / 5.0).sin(), 50.0 + 40.0 * (t / 5.0).sin(), tr("made up", "inventada"))?;
        out.flush()?;
        std::thread::sleep(Duration::from_secs(1));
    }
}
