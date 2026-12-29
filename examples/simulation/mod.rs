//! Made-up processes for the terminal demo and the website. Reads nothing from the computer.
use crate::model::{GpuSample, ProcessRow, Snapshot};

const TOTAL_RAM: f64 = 32.0;
const NAMES: [&str; 12] = ["browser.exe", "editor.exe", "explorer.exe", "svchost.exe", "music.exe", "dwm.exe",
    "mail.exe", "terminal.exe", "System", "notes.exe", "backup.exe", "csrss.exe"];

/// Irregular wave between 0 and 1, always the same for the same instant.
pub fn wave(t: f64, k: f64) -> f64 { ((t * 0.9 + k).sin() * 0.5 + 0.5) * ((t * 0.37 + k * 2.0).cos() * 0.5 + 0.5) }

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

/// Graphics card: the editor, the browser and the window manager use it all the time.
pub fn gpu(t: f64, burst: f64) -> GpuSample {
    let round = |v: f64| (v * 10.0).round() / 10.0;
    let processes: std::collections::HashMap<u32, f64> = [(1000, 4.0 + 22.0 * wave(t * 1.4, 1.0)), (1004, 2.0 + 14.0 * wave(t, 4.0)), (1020, 2.0 + 5.0 * wave(t * 2.0, 2.5)),
        (1016, 1.5 * wave(t, 6.0)), (9120, 34.0 * burst)].into_iter().map(|(pid, v)| (pid, round(v))).filter(|p| p.1 > 0.0).collect();
    let used = 2.1 + 0.5 * wave(t, 3.0) + 1.8 * burst;
    GpuSample { total: Some(processes.values().sum::<f64>().min(100.0)), memory: Some(((used * 1073741824.0) as u64, 8 << 30)), processes }
}

/// Use of each logical processor: a few work more, as in a real PC.
pub fn cores(t: f64, burst: f64) -> Vec<Option<f64>> {
    (0..14).map(|i| { let k = f64::from(i); let base = if i % 5 == 0 { 34.0 } else { 9.0 };
        Some((base * wave(t * 0.7 + k * 1.7, k) + 4.0 + (80.0 - 3.0 * k) * burst).clamp(0.0, 100.0)) }).collect()
}
