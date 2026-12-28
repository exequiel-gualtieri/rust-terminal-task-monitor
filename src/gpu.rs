//! Graphics card use, read from the performance counters Windows keeps for Task Manager.
//! Read-only and without administrator rights. It only asks DXGI for the memory size of each card.
use crate::model::{gpu_luid, gpu_usage, GpuSample};
use std::{collections::HashSet, ffi::c_void, mem::{size_of, zeroed}, ptr::{null, null_mut}};

type Handle = *mut c_void;
const DOUBLE: u32 = 0x200;
const NO_CAP: u32 = 0x8000; // several processes can add up to more than the rounding allows
const MORE_DATA: u32 = 0x8000_07d2;
/// Below this, the card is taken as integrated and its shared memory is shown.
const INTEGRATED: u64 = 1 << 30;

#[repr(C)] struct Item { name: *const u16, status: u32, value: f64 }
#[repr(C)] struct AdapterDesc {
    name: [u16; 128], vendor: u32, device: u32, subsystem: u32, revision: u32,
    dedicated: usize, dedicated_system: usize, shared: usize, luid_low: u32, luid_high: i32, flags: u32,
}
#[repr(C)] struct Guid(u32, u16, u16, [u8; 8]);
#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(source: *const u16, user: usize, query: *mut Handle) -> u32;
    fn PdhAddEnglishCounterW(query: Handle, path: *const u16, user: usize, counter: *mut Handle) -> u32;
    fn PdhCollectQueryData(query: Handle) -> u32;
    fn PdhGetFormattedCounterArrayW(counter: Handle, format: u32, bytes: *mut u32, count: *mut u32, items: *mut Item) -> u32;
    fn PdhCloseQuery(query: Handle) -> u32;
}
#[link(name = "dxgi")]
extern "system" { fn CreateDXGIFactory1(id: *const Guid, factory: *mut Handle) -> i32; }

struct Adapter { luid: u64, dedicated: u64, shared: u64 }

/// COM object released on drop.
struct Com(Handle);
impl Com {
    /// Address of a method by its position in the table.
    /// # Safety
    /// `index` must exist in the interface of this object.
    unsafe fn method(&self, index: usize) -> *const c_void { *(*self.0.cast::<*const *const c_void>()).add(index) }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: Release is always the third method, and this is the only reference.
        unsafe { std::mem::transmute::<*const c_void, unsafe extern "system" fn(Handle) -> u32>(self.method(2))(self.0); }
    }
}

/// Every real card. The software renderer is left out.
fn adapters() -> Vec<Adapter> {
    const FACTORY1: Guid = Guid(0x770a_ae78, 0xf26f, 0x4dba, [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87]);
    const ENUM_ADAPTERS1: usize = 12;
    const GET_DESC1: usize = 10;
    const SOFTWARE: u32 = 2;
    let (mut found, mut raw) = (Vec::new(), null_mut());
    // SAFETY: the positions belong to IDXGIFactory1 and IDXGIAdapter1, whose layout never changes.
    // Each object is checked before use and every output has the right size.
    unsafe {
        if CreateDXGIFactory1(&FACTORY1, &mut raw) < 0 || raw.is_null() { return found; }
        let factory = Com(raw);
        let next: unsafe extern "system" fn(Handle, u32, *mut Handle) -> i32 = std::mem::transmute(factory.method(ENUM_ADAPTERS1));
        for i in 0..16 {
            let mut raw = null_mut();
            if next(factory.0, i, &mut raw) < 0 || raw.is_null() { break; }
            let adapter = Com(raw);
            let describe: unsafe extern "system" fn(Handle, *mut AdapterDesc) -> i32 = std::mem::transmute(adapter.method(GET_DESC1));
            let mut d: AdapterDesc = zeroed();
            if describe(adapter.0, &mut d) < 0 || d.flags & SOFTWARE != 0 { continue; }
            found.push(Adapter { luid: u64::from(d.luid_high as u32) << 32 | u64::from(d.luid_low), dedicated: d.dedicated as u64, shared: d.shared as u64 });
        }
    }
    found
}

/// Whether there is a real card, and not only the renderer of Windows.
pub fn has_card() -> bool { !adapters().is_empty() }

pub struct Gpu { query: Handle, engines: Handle, dedicated: Handle, shared: Handle, buffer: Vec<u64>, main: Option<Adapter>, cards: HashSet<u64>, others: HashSet<u64>, warm: bool }
impl Gpu {
    /// None if this Windows has no graphics card counters.
    pub fn open() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: valid output. The query is closed on drop.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 { return None; }
        let mut gpu = Self { query, engines: null_mut(), dedicated: null_mut(), shared: null_mut(), buffer: Vec::new(), main: None, cards: HashSet::new(), others: HashSet::new(), warm: false };
        let add = |path: &str| {
            let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
            let mut counter = null_mut();
            // SAFETY: live query, null-terminated path and valid output.
            (unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0).then_some(counter)
        };
        gpu.engines = add(r"\GPU Engine(*)\Utilization Percentage")?;
        // Memory is optional: null means not available.
        gpu.dedicated = add(r"\GPU Adapter Memory(*)\Dedicated Usage").unwrap_or(null_mut());
        gpu.shared = add(r"\GPU Adapter Memory(*)\Shared Usage").unwrap_or(null_mut());
        gpu.find_main();
        Some(gpu)
    }
    fn find_main(&mut self) {
        let found = adapters();
        self.cards = found.iter().map(|a| a.luid).collect();
        self.main = found.into_iter().max_by_key(|a| a.dedicated);
    }
    /// Windows keeps the NPU in the same counters. Only what DXGI lists is a graphics card.
    fn only_cards(&mut self, list: &mut Vec<(String, f64)>) {
        let unknown: HashSet<u64> = list.iter().filter_map(|(name, _)| gpu_luid(name)).filter(|l| !self.cards.contains(l) && !self.others.contains(l)).collect();
        // A card gets another identifier when its driver restarts, so the list is read again once.
        if !unknown.is_empty() { self.find_main(); self.others.extend(unknown.difference(&self.cards)); }
        if !self.cards.is_empty() { list.retain(|(name, _)| gpu_luid(name).is_some_and(|l| self.cards.contains(&l))); }
    }

    /// None if there is no card right now. The first reading has no percentages yet.
    pub fn read(&mut self) -> Option<GpuSample> {
        // SAFETY: live query owned by this object.
        if unsafe { PdhCollectQueryData(self.query) } != 0 { self.warm = false; return None; }
        let mut sample = GpuSample::default();
        if std::mem::replace(&mut self.warm, true) {
            let mut list = self.values(self.engines)?;
            self.only_cards(&mut list);
            let (total, processes) = gpu_usage(list.iter().map(|(name, value)| (name.as_str(), *value)));
            (sample.total, sample.processes) = (Some(total), processes);
        }
        sample.memory = self.memory();
        Some(sample)
    }
    fn memory(&mut self) -> Option<(u64, u64)> {
        let main = self.main.as_ref()?;
        let (counter, luid, total) = if main.dedicated >= INTEGRATED { (self.dedicated, main.luid, main.dedicated) } else { (self.shared, main.luid, main.shared) };
        let list = self.values(counter)?;
        let mut mine = list.iter().filter(|(name, _)| gpu_luid(name) == Some(luid)).map(|x| x.1).peekable();
        // The identifier changes when the driver restarts.
        if mine.peek().is_none() { self.find_main(); return None; }
        Some((mine.sum::<f64>().max(0.0) as u64, total))
    }
    /// Name and value of each instance of a counter.
    fn values(&mut self, counter: Handle) -> Option<Vec<(String, f64)>> {
        if counter.is_null() { return None; }
        for _ in 0..4 {
            let (mut bytes, mut count) = ((self.buffer.len() * 8) as u32, 0);
            let items = if bytes == 0 { null_mut() } else { self.buffer.as_mut_ptr().cast::<Item>() };
            // SAFETY: the buffer is aligned to 8 bytes and `bytes` is its exact size.
            let status = unsafe { PdhGetFormattedCounterArrayW(counter, DOUBLE | NO_CAP, &mut bytes, &mut count, items) };
            if status == MORE_DATA { self.buffer.resize(bytes as usize / 8 + 512, 0); continue; }
            if status != 0 || count as usize * size_of::<Item>() > self.buffer.len() * 8 { return None; }
            // SAFETY: Windows has just written `count` items, and their names, inside the buffer.
            let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
            return Some(items.iter().filter(|i| i.status <= 1).map(|i| {
                // SAFETY: null-terminated name inside the buffer.
                let name = unsafe { let n = (0..1024).take_while(|&k| *i.name.add(k) != 0).count(); std::slice::from_raw_parts(i.name, n) };
                (String::from_utf16_lossy(name), i.value)
            }).collect());
        }
        None
    }
}
impl Drop for Gpu {
    // SAFETY: closes its own query once, with all its counters.
    fn drop(&mut self) { unsafe { PdhCloseQuery(self.query); } }
}
