//! Made-up processes for the terminal demo and the website. Reads nothing from the computer.
use crate::model::{ProcessRow, Snapshot};

const TOTAL_RAM: f64 = 32.0;
const NAMES: [&str; 12] = ["browser.exe", "editor.exe", "explorer.exe", "svchost.exe", "music.exe", "dwm.exe",
    "mail.exe", "terminal.exe", "System", "notes.exe", "backup.exe", "csrss.exe"];

/// Irregular wave between 0 and 1, always the same for the same instant.
fn wave(t: f64, k: f64) -> f64 { ((t * 0.9 + k).sin() * 0.5 + 0.5) * ((t * 0.37 + k * 2.0).cos() * 0.5 + 0.5) }

/// Overall CPU and memory. `burst`, from 0 to 1, is the load of compiler.exe.
pub fn global(t: f64, burst: f64) -> (f64, Option<(u64, u64)>) {
    let cpu = 7.0 + 16.0 * wave(t, 0.0) + 7.0 * (t * 3.1).sin().abs() + 4.0 * (t * 7.7).sin().abs() + 58.0 * burst;
    let gib = 14.0 + 1.6 * wave(t, 2.0) + 5.0 * burst;
    (cpu.min(100.0), Some(((gib * 1073741824.0) as u64, (TOTAL_RAM * 1073741824.0) as u64)))
}

pub fn snapshot(t: f64, burst: f64, sequence: u64) -> Snapshot {
    let row = |pid: u32, name: &str, cpu: f64, mib: f64| ProcessRow { pid, name: name.into(), ram: Some((mib * 1048576.0) as u64),
        cpu: Some((cpu * 10.0).round() / 10.0), cpu_readable: true };
    let mut rows: Vec<_> = (0..180u32).map(|i| {
        let k = f64::from(i);
        row(1000 + i * 4, NAMES[i as usize % NAMES.len()], wave(t, k * 1.7) * 9.0 / (1.0 + k * 0.45), 780.0 / (1.0 + k * 0.3) * (1.0 + 0.1 * wave(t, k)) + 4.0)
    }).collect();
    if burst > 0.0 { rows.push(row(9120, "compiler.exe", 58.0 * burst, 260.0 + 1900.0 * burst)); }
    let (cpu, memory) = global(t, burst);
    Snapshot { sequence, sample_ms: 3.0 + wave(t, 5.0), cpu: Some(cpu), memory, rows, truncated: false, enumeration_ok: true }
}
