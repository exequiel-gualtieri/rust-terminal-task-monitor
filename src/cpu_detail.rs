use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
const LIMIT: usize = 4096;
const ALL_GROUPS: u16 = 0xffff;

#[derive(Clone, Debug)]
pub struct CpuDetail {
    pub name: String,
    pub logical: usize,
    pub physical: Option<usize>,
    pub sockets: Option<usize>,
    pub base_mhz: Option<u32>,
    pub current_mhz: Option<u32>,
    pub uptime_secs: u64,
    pub usages: Vec<Option<f64>>,
    pub threads: Option<u64>,
    pub handles: Option<u64>,
    pub l1_kb: Option<u64>,
    pub l2_kb: Option<u64>,
    pub l3_kb: Option<u64>,
}

#[repr(C)]
struct PdhValue {
    status: u32,
    value: f64,
}

#[repr(C)]
struct PerformanceInfo {
    cb: u32,
    sizes: [usize; 10],
    handle_count: u32,
    process_count: u32,
    thread_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPower {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetActiveProcessorGroupCount() -> u16;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn GetLogicalProcessorInformationEx(relation: u32, buffer: *mut c_void, length: *mut u32) -> i32;
    fn GetTickCount64() -> u64;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(key: Handle, subkey: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(source: *const u16, user_data: usize, query: *mut Handle) -> u32;
    fn PdhAddEnglishCounterW(query: Handle, path: *const u16, user_data: usize, counter: *mut Handle) -> u32;
    fn PdhCollectQueryData(query: Handle) -> u32;
    fn PdhGetFormattedCounterValue(counter: Handle, format: u32, kind: *mut u32, value: *mut PdhValue) -> i32;
    fn PdhCloseQuery(query: Handle) -> u32;
}

#[link(name = "psapi")]
extern "system" {
    fn GetPerformanceInfo(info: *mut PerformanceInfo, size: u32) -> i32;
}

#[link(name = "powrprof")]
extern "system" {
    fn CallNtPowerInformation(level: i32, input: *mut c_void, input_len: u32, output: *mut c_void, output_len: u32) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn cpu_name() -> String {
    let subkey = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let field = wide("ProcessorNameString");
    let mut data = [0u16; 512];
    let mut bytes = (data.len() * size_of::<u16>()) as u32;
    // SAFETY: predefined registry handle and NUL-terminated input; output buffer is sized by bytes.
    let status = unsafe {
        RegGetValueW(0x80000002u32 as i32 as isize as Handle, subkey.as_ptr(), field.as_ptr(), 2, null_mut(), data.as_mut_ptr().cast(), &mut bytes)
    };
    if status != 0 || bytes as usize > data.len() * 2 || bytes % 2 != 0 {
        return String::new();
    }
    let end = data[..bytes as usize / 2].iter().position(|&x| x == 0).unwrap_or(bytes as usize / 2);
    String::from_utf16_lossy(&data[..end]).trim().to_owned()
}

#[allow(unused_unsafe)] // CPUID was unsafe on the supported MSRV.
fn base_mhz() -> Option<u32> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        #[cfg(target_arch = "x86")]
        use std::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
        use std::arch::x86_64::__cpuid;
        // SAFETY: CPUID is supported on Windows-compatible x86/x64; check maximum leaf before reading 0x16.
        let max = unsafe { __cpuid(0) }.eax;
        if max >= 0x16 {
            // SAFETY: leaf availability was checked above; EAX low 16 bits report base MHz.
            let mhz = unsafe { __cpuid(0x16) }.eax & 0xffff;
            return (mhz > 0).then_some(mhz);
        }
    }
    None
}

#[derive(Default)]
struct Topology {
    physical: Option<usize>,
    sockets: Option<usize>,
    cache_kb: [Option<u64>; 3],
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn parse_topology(data: &[u8]) -> Option<Topology> {
    let mut at = 0usize;
    let mut physical = 0usize;
    let mut sockets = 0usize;
    let mut caches = [0u64; 3];
    while at < data.len() {
        let relation = read_u32(data, at)?;
        let size = read_u32(data, at + 4)? as usize;
        if size < 8 { return None; }
        let end = at.checked_add(size)?;
        let record = data.get(at..end)?;
        match relation {
            0 => physical = physical.checked_add(1)?,
            3 => sockets = sockets.checked_add(1)?,
            2 => {
                let level = *record.get(8)? as usize;
                if (1..=3).contains(&level) {
                    let bytes = read_u32(record, 12)? as u64;
                    caches[level - 1] = caches[level - 1].checked_add(bytes)?;
                }
            }
            _ => {}
        }
        at = end;
    }
    Some(Topology {
        physical: (physical > 0).then_some(physical),
        sockets: (sockets > 0).then_some(sockets),
        cache_kb: caches.map(|n| (n > 0).then_some(n / 1024)),
    })
}

fn topology() -> Option<Topology> {
    const RELATION_ALL: u32 = 0xffff;
    let mut len = 0u32;
    // SAFETY: documented probe with null buffer and writable length.
    unsafe { GetLogicalProcessorInformationEx(RELATION_ALL, null_mut(), &mut len); }
    if len == 0 || len > 4 * 1024 * 1024 { return None; }
    // Aligned allocation for variable-size C records; bytes are parsed safely afterward.
    let words = (len as usize).div_ceil(size_of::<usize>());
    let mut data = vec![0usize; words];
    let maximum = words * size_of::<usize>();
    // SAFETY: data has sufficient aligned storage for len; function also reports actual size.
    let ok = unsafe { GetLogicalProcessorInformationEx(RELATION_ALL, data.as_mut_ptr().cast(), &mut len) };
    if ok == 0 || len as usize > maximum { return None; }
    // SAFETY: initialized allocation contains len bytes, and is only borrowed for parsing.
    parse_topology(unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), len as usize) })
}

fn performance_counts() -> Option<(u64, u64)> {
    // SAFETY: C struct consists solely of integer fields, for which zero is valid.
    let mut value: PerformanceInfo = unsafe { zeroed() };
    value.cb = size_of::<PerformanceInfo>() as u32;
    // SAFETY: writable correctly-sized C structure.
    let ok = unsafe { GetPerformanceInfo(&mut value, size_of::<PerformanceInfo>() as u32) };
    (ok != 0).then_some((value.thread_count.into(), value.handle_count.into()))
}

fn current_mhz(logical: usize, groups: u16) -> Option<u32> {
    // This API's output semantics for multiple processor groups are not used; report unavailable.
    if logical == 0 || logical > LIMIT || groups != 1 { return None; }
    let mut buffer = vec![ProcessorPower::default(); logical];
    let length = (buffer.len() * size_of::<ProcessorPower>()) as u32;
    // SAFETY: ProcessorInformation (11) reads current power data; output is correctly sized.
    let result = unsafe { CallNtPowerInformation(11, null_mut(), 0, buffer.as_mut_ptr().cast(), length) };
    if result != 0 || buffer.iter().any(|entry| entry.current_mhz == 0) { return None; }
    let sum: u64 = buffer.iter().map(|entry| u64::from(entry.current_mhz)).sum();
    Some((sum / logical as u64) as u32)
}

/// Windows gets the use of a processor as 100 minus its idle time. In a quarter of a second that time can come out
/// slightly longer than the interval, and then it answers with "negative value": the processor was idle.
fn busy(result: u32, status: u32, value: f64) -> Option<f64> {
    const NEGATIVE_VALUE: u32 = 0x8000_07d8;
    if result == NEGATIVE_VALUE || status == NEGATIVE_VALUE { return Some(0.0); }
    (result == 0 && status <= 1 && value.is_finite()).then(|| value.clamp(0.0, 100.0))
}

struct UsageQuery {
    // PDH handle encoded as integer; unique ownership and all calls require &mut self or &self.
    query: usize,
    counters: Vec<usize>,
    primed: bool,
}
impl UsageQuery {
    fn new(groups: &[u32]) -> Option<Self> {
        let mut handle = null_mut();
        // SAFETY: null source selects local real-time data; output is writable.
        if unsafe { PdhOpenQueryW(null(), 0, &mut handle) } != 0 || handle.is_null() { return None; }
        let mut value = Self { query: handle as usize, counters: Vec::new(), primed: false };
        for (group, count) in groups.iter().enumerate() {
            for index in 0..*count {
                let path = wide(&format!(r"\Processor Information({group},{index})\% Processor Time"));
                let mut counter = null_mut();
                // SAFETY: owned query, valid NUL-terminated path, writable handle output.
                let ok = unsafe { PdhAddEnglishCounterW(handle, path.as_ptr(), 0, &mut counter) } == 0;
                value.counters.push(if ok { counter as usize } else { 0 });
            }
        }
        if value.counters.iter().all(|&x| x == 0) { return None; }
        Some(value)
    }

    fn sample(&mut self) -> Vec<Option<f64>> {
        // SAFETY: uniquely-owned live query; collection does not retain Rust references.
        let collected = unsafe { PdhCollectQueryData(self.query as Handle) } == 0;
        let ready = collected && self.primed;
        self.primed = collected;
        self.counters.iter().map(|&counter| {
            if !ready || counter == 0 { return None; }
            let mut value = PdhValue { status: 0, value: 0.0 };
            // SAFETY: counter belongs to live query and output C union contains a double.
            let result = unsafe { PdhGetFormattedCounterValue(counter as Handle, 0x200, null_mut(), &mut value) };
            busy(result as u32, value.status, value.value)
        }).collect()
    }
}
impl Drop for UsageQuery {
    fn drop(&mut self) {
        // SAFETY: this object uniquely owns the query and all its counter handles.
        unsafe { PdhCloseQuery(self.query as Handle); }
    }
}

/// Real speed of the processor: the nominal one by its current performance, over 100% with turbo.
/// The speed that Windows gives directly is usually the nominal one.
pub struct CpuSpeed { query: Handle, nominal: Handle, performance: Handle }
impl CpuSpeed {
    /// None if this Windows does not have the counters.
    pub fn open() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: null source selects local real-time data; output is writable. Closed on drop.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 || query.is_null() { return None; }
        let mut speed = Self { query, nominal: null_mut(), performance: null_mut() };
        for (path, counter) in [(r"\Processor Information(_Total)\Processor Frequency", &mut speed.nominal), (r"\Processor Information(_Total)\% Processor Performance", &mut speed.performance)] {
            // SAFETY: owned query, NUL-terminated path and writable handle output.
            if unsafe { PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, counter) } != 0 { return None; }
        }
        // The first reading is only something to compare with.
        speed.read();
        Some(speed)
    }
    /// In MHz, since the last reading.
    pub fn read(&mut self) -> Option<u64> {
        const DOUBLE_NO_CAP: u32 = 0x8200;
        // SAFETY: uniquely-owned live query.
        if unsafe { PdhCollectQueryData(self.query) } != 0 { return None; }
        let value = |counter: Handle| {
            let mut value = PdhValue { status: 0, value: 0.0 };
            // SAFETY: counter belongs to live query and output C union contains a double.
            let result = unsafe { PdhGetFormattedCounterValue(counter, DOUBLE_NO_CAP, null_mut(), &mut value) };
            (result == 0 && value.status <= 1 && value.value.is_finite() && value.value > 0.0).then_some(value.value)
        };
        Some((value(self.nominal)? * value(self.performance)? / 100.0).round() as u64).filter(|mhz| (1..20_000).contains(mhz))
    }
}
impl Drop for CpuSpeed {
    fn drop(&mut self) {
        // SAFETY: this object uniquely owns the query and its counters.
        unsafe { PdhCloseQuery(self.query); }
    }
}

pub struct CpuDetailSampler {
    name: String,
    logical: usize,
    groups: u16,
    topology: Topology,
    base: Option<u32>,
    usage: Option<UsageQuery>,
}
impl CpuDetailSampler {
    pub fn new() -> Self {
        // SAFETY: read-only system calls with no pointer arguments.
        let groups = unsafe { GetActiveProcessorGroupCount() };
        // SAFETY: documented all-groups value; returns active logical processors.
        let logical = unsafe { GetActiveProcessorCount(ALL_GROUPS) } as usize;
        let logical = if logical <= LIMIT { logical } else { 0 };
        let group_counts: Vec<u32> = if groups > 0 && groups as usize <= LIMIT && logical > 0 {
            // SAFETY: enumerate only the group indices reported by Windows.
            (0..groups).map(|g| unsafe { GetActiveProcessorCount(g) }).collect()
        } else { Vec::new() };
        let usage = if group_counts.iter().try_fold(0usize, |n, &x| n.checked_add(x as usize)) == Some(logical) {
            UsageQuery::new(&group_counts)
        } else { None };
        Self {
            name: cpu_name(),
            logical,
            groups,
            topology: topology().unwrap_or_default(),
            base: base_mhz(),
            usage,
        }
    }
    pub fn sample(&mut self) -> CpuDetail {
        let usages = self.usage.as_mut().map(UsageQuery::sample).unwrap_or_else(|| vec![None; self.logical]);
        let counts = performance_counts();
        CpuDetail {
            name: self.name.clone(),
            logical: self.logical,
            physical: self.topology.physical,
            sockets: self.topology.sockets,
            base_mhz: self.base,
            current_mhz: current_mhz(self.logical, self.groups),
            // SAFETY: read-only system uptime, no pointer arguments.
            uptime_secs: unsafe { GetTickCount64() } / 1000,
            usages,
            threads: counts.map(|x| x.0),
            handles: counts.map(|x| x.1),
            l1_kb: self.topology.cache_kb[0],
            l2_kb: self.topology.cache_kb[1],
            l3_kb: self.topology.cache_kb[2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_corrupt_topology() {
        assert!(parse_topology(&[0; 8]).is_none());
        assert!(parse_topology(&[1; 7]).is_none());
    }
    #[test]
    fn a_negative_reading_is_an_idle_processor() {
        assert_eq!((busy(0x8000_07d8, 0, 0.0), busy(0, 0x8000_07d8, 0.0), busy(0, 0, -0.4), busy(0, 1, 100.2)), (Some(0.0), Some(0.0), Some(0.0), Some(100.0)));
        assert_eq!((busy(0, 0, 12.5), busy(0x8000_07d5, 0, 1.0), busy(0, 0, f64::NAN)), (Some(12.5), None, None));
    }
    #[test]
    fn first_sample_is_baseline() {
        let mut sampler = CpuDetailSampler::new();
        let data = sampler.sample();
        assert_eq!(data.usages.len(), data.logical);
        assert!(data.usages.iter().all(Option::is_none));
    }
}
