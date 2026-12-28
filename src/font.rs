//! The fonts of the program, and what the terminal can draw. A font belongs to the window, not to the program in it:
//! - Classic console: `Loaded` lends it our font while the panel is open. Nothing is installed.
//! - Windows Terminal draws labels and corners by itself, and keeps the rest in the memory of the window (`tui::DRAWINGS`). Nothing
//!   is installed either. For the versions and PCs that cannot do it, `prepare` installs a font of symbols: a command of its
//!   own that the panel never calls. Its profile keeps the usual font and adds ours as a second
//!   one, for the characters that the first lacks: if ours fails, the window is still fine.
//!
//! Windows Terminal 1.25 divides by zero if the main font of a profile is registered but cannot be read. So an installed
//! file is never written over, and nothing is installed or removed while any of its windows is open.
use crate::tui::Look;
use std::{ffi::{c_void, OsString}, os::windows::ffi::{OsStrExt, OsStringExt}, path::{Path, PathBuf}, ptr::{null, null_mut}};
type Handle = *mut c_void;

const CONSOLE: &[u8] = include_bytes!("../fonts/TaskmonConsole.ttf");
const SYMBOLS: &[u8] = include_bytes!("../fonts/TaskmonSymbols.ttf");
const LICENSE: &str = include_str!("../fonts/LICENSE-fonts.txt");
const CONSOLE_FACE: &str = "Taskmon Console 1";
// The number changes with the font (tools/make-font.py), so that a new one never takes the place of another.
const SYMBOLS_FACE: &str = "Taskmon Symbols 1";
const SYMBOLS_FILE: &str = "TaskmonSymbols-1.ttf";
/// What the Icons module installed up to 1.1.0, and its test versions: file and name in the registry.
const OLD: [(&str, &str); 2] = [("CascadiaMonoNF-Regular-taskmon.ttf", "Cascadia Mono NF (taskmon) (TrueType)"), ("TaskmonMono-Regular.ttf", "Taskmon Mono (TrueType)")];
const FONTS_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";
const PROFILE: &str = "Task Monitor";
const FAMILIES: [&str; 2] = ["Microsoft.WindowsTerminal_8wekyb3d8bbwe", "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe"];
/// The first one that draws labels by itself and takes several fonts.
const TERMINAL: (u32, u32) = (1, 21);

#[repr(C)] #[derive(Clone, Copy)] struct Coord { x: i16, y: i16 }
#[repr(C)] #[derive(Clone, Copy)] struct FontInfo { size: u32, index: u32, cell: Coord, family: u32, weight: u32, face: [u16; 32] }
#[repr(C)] struct Guid(u32, u16, u16, [u8; 8]);
const LOCAL_APP_DATA: Guid = Guid(0xf1b3_2785, 0x6fba, 0x4fcf, [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91]);
const HKCU: Handle = 0x8000_0001u32 as i32 as isize as Handle;

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(which: u32) -> Handle;
    fn GetConsoleWindow() -> Handle;
    fn GetCurrentConsoleFontEx(h: Handle, maximized: i32, info: *mut FontInfo) -> i32;
    fn SetCurrentConsoleFontEx(h: Handle, maximized: i32, info: *const FontInfo) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(h: Handle) -> i32;
    fn GetPackagesByPackageFamily(family: *const u16, count: *mut u32, names: *mut *mut u16, len: *mut u32, buffer: *mut u16) -> i32;
}
#[link(name = "user32")]
extern "system" { fn GetClassNameW(window: Handle, name: *mut u16, len: i32) -> i32; fn GetAncestor(window: Handle, which: u32) -> Handle; }
#[link(name = "gdi32")]
extern "system" { fn AddFontResourceExW(file: *const u16, flags: u32, reserved: *const c_void) -> i32; fn RemoveFontResourceExW(file: *const u16, flags: u32, reserved: *const c_void) -> i32; }
#[link(name = "shell32")]
extern "system" { fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: Handle, path: *mut *mut u16) -> i32; }
#[link(name = "ole32")]
extern "system" { fn CoTaskMemFree(p: *mut c_void); }
#[link(name = "advapi32")]
extern "system" {
    fn RegCreateKeyExW(key: Handle, name: *const u16, reserved: u32, class: *const u16, options: u32, access: u32, security: *const c_void, out: *mut Handle, disposition: *mut u32) -> i32;
    fn RegSetValueExW(key: Handle, name: *const u16, reserved: u32, kind: u32, data: *const u8, len: u32) -> i32;
    fn RegGetValueW(key: Handle, path: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    fn RegDeleteValueW(key: Handle, name: *const u16) -> i32;
    fn RegCloseKey(key: Handle) -> i32;
}
const PRIVATE: u32 = 0x10; // only for this process

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> { s.as_ref().encode_wide().chain([0]).collect() }
fn class(window: Handle) -> String {
    let mut name = [0u16; 64];
    // SAFETY: buffer with its stated size. With a null window the text stays empty.
    let n = unsafe { GetClassNameW(window, name.as_mut_ptr(), 64) }.clamp(0, 64) as usize;
    String::from_utf16_lossy(&name[..n])
}
/// The console of Windows itself, and not one behind another terminal.
// SAFETY: a plain call that returns the window or null.
pub fn classic() -> bool { class(unsafe { GetConsoleWindow() }) == "ConsoleWindowClass" }
/// Windows Terminal owns the hidden window of its consoles, also when Windows opens the program in it.
fn in_terminal() -> bool {
    const ROOT_OWNER: u32 = 3;
    // SAFETY: plain calls; null is answered with null.
    let owner = class(unsafe { GetAncestor(GetConsoleWindow(), ROOT_OWNER) });
    owner == "CASCADIA_HOSTING_WINDOW_CLASS" || std::env::var_os("WT_SESSION").is_some() && std::env::var_os("TERM_PROGRAM").is_none()
}
/// "Microsoft.WindowsTerminal_1.25.3551.0_x64__8wekyb3d8bbwe" to 1.25
fn version(package: &str) -> Option<(u32, u32)> { let mut n = package.split('_').nth(1)?.split('.').map(|n| n.parse().ok()); Some((n.next()??, n.next()??)) }
/// Newest Windows Terminal of this user.
fn terminal() -> Option<(u32, u32)> {
    FAMILIES.iter().filter_map(|family| {
        let (family, mut count, mut len) = (wide(family), 0, 0);
        // SAFETY: the first call only asks for the sizes; the second one gets buffers with them, and `names` points inside `text`.
        unsafe {
            GetPackagesByPackageFamily(family.as_ptr(), &mut count, null_mut(), &mut len, null_mut());
            if count == 0 || len == 0 || count > 64 || len > 65_536 { return None; }
            let (mut names, mut text) = (vec![null_mut(); count as usize], vec![0u16; len as usize]);
            if GetPackagesByPackageFamily(family.as_ptr(), &mut count, names.as_mut_ptr(), &mut len, text.as_mut_ptr()) != 0 { return None; }
            String::from_utf16_lossy(&text).split('\0').filter_map(version).max()
        }
    }).max()
}

/// The first one that passes them on, as its console no longer rewrites what the programs send.
const KEEPS: (u32, u32) = (1, 22);
/// Direct2D does not draw them: Windows Terminal uses it without a graphics card, or if its settings say so.
fn draws_with_the_card() -> bool {
    let plain = |family: &&str| local_app_data().and_then(|base| std::fs::read_to_string(base.join("Packages").join(family).join(r"LocalState\settings.json")).ok())
        .is_none_or(|text| { let text: String = text.to_lowercase().split_whitespace().collect(); !text.contains("\"direct2d\"") && !text.contains("softwarerendering\":true") });
    FAMILIES.iter().all(|f| plain(f)) && crate::gpu::has_card()
}
/// What this window can draw. `symbols`: it was opened by the profile that `prepare` writes.
pub fn look(symbols: bool) -> Look {
    if classic() || !in_terminal() { return Look::Plain; }
    match terminal() {
        None => Look::Plain,
        Some(v) if v < TERMINAL => Look::Plain,
        _ if symbols && Setup::new().is_some_and(|s| s.ready()) => Look::Symbols,
        Some(v) if v >= KEEPS && draws_with_the_card() => Look::Memory,
        _ => Look::Shapes,
    }
}

/// Our font in this classic console. Dropping it gives back the one it had.
pub struct Loaded { file: PathBuf, before: FontInfo }
impl Loaded {
    pub fn new() -> Option<Self> {
        if !classic() { return None; }
        let folder = local_app_data()?.join(r"Temp\taskmon-font");
        std::fs::create_dir_all(&folder).ok()?;
        for old in std::fs::read_dir(&folder).ok()?.flatten() {
            // Left by a window that was closed at once. While its program lives, it is not ours to touch.
            let gone = old.path().file_stem().and_then(|s| s.to_str()?.parse().ok()).is_some_and(|pid| !running(pid));
            if gone { unload(&old.path()); let _ = std::fs::remove_file(old.path()); }
        }
        let file = folder.join(format!("{}.ttf", std::process::id()));
        std::fs::write(&file, CONSOLE).ok()?;
        let before = current()?;
        let mut font = FontInfo { index: 0, family: 0x36, weight: 400, face: [0; 32], ..before };
        font.cell.x = 0; // the width that goes with the same height
        for (to, from) in font.face.iter_mut().zip(wide(CONSOLE_FACE)) { *to = from; }
        let loaded = Self { file, before };
        // SAFETY: null-terminated path of the file just written; without flags, the console can also see it.
        if unsafe { AddFontResourceExW(wide(&loaded.file).as_ptr(), 0, null()) } == 0 { return None; }
        (set(&font) && current().is_some_and(|now| now.face == font.face)).then_some(loaded)
    }
}
impl Drop for Loaded {
    fn drop(&mut self) {
        // The window goes back to its font before this one disappears.
        set(&self.before);
        unload(&self.file);
        for _ in 0..20 {
            if std::fs::remove_file(&self.file).is_ok() { break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
fn output() -> Handle {
    // SAFETY: a standard handle of this process, which is not closed.
    unsafe { GetStdHandle(-11i32 as u32) }
}
fn current() -> Option<FontInfo> {
    // SAFETY: a plain structure valid when zeroed, with its size in the first field as Windows asks.
    unsafe {
        let mut font: FontInfo = std::mem::zeroed();
        font.size = std::mem::size_of::<FontInfo>() as u32;
        (GetCurrentConsoleFontEx(output(), 0, &mut font) != 0).then_some(font)
    }
}
// SAFETY: complete structure, read from Windows or built from one.
fn set(font: &FontInfo) -> bool { unsafe { SetCurrentConsoleFontEx(output(), 0, font) != 0 } }
/// Each call undoes one load, and there may have been several.
fn unload(file: &Path) {
    let file = wide(file);
    // SAFETY: null-terminated path, with the flags used when loading it.
    for _ in 0..8 { if unsafe { RemoveFontResourceExW(file.as_ptr(), 0, null()) } == 0 { break; } }
}
fn running(pid: u32) -> bool {
    // SAFETY: query-only access; the handle is closed once.
    unsafe { let h = OpenProcess(0x1000, 0, pid); if h.is_null() { return false; } CloseHandle(h); true }
}
fn local_app_data() -> Option<PathBuf> {
    let mut path = null_mut();
    // SAFETY: valid identifier and output. Windows returns a null-terminated text, freed once after copying it.
    unsafe {
        let found = SHGetKnownFolderPath(&LOCAL_APP_DATA, 0, null_mut(), &mut path) >= 0 && !path.is_null();
        let base = found.then(|| { let n = (0..).take_while(|i| *path.add(*i) != 0).count(); PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, n))) });
        CoTaskMemFree(path.cast());
        base.filter(|p| p.is_dir())
    }
}

/// What Windows Terminal needs to use our symbols: a font and a profile, both only for this user.
struct Setup { fonts: PathBuf, profile: PathBuf }
impl Setup {
    fn new() -> Option<Self> {
        let base = local_app_data()?;
        Some(Self { fonts: base.join(r"Microsoft\Windows\Fonts"), profile: base.join(r"Microsoft\Windows Terminal\Fragments\taskmon\taskmon.json") })
    }
    fn file(&self) -> PathBuf { self.fonts.join(SYMBOLS_FILE) }
    /// The file is there, whole, and it is the one that Windows has in its list. It is not read again: the panel asks at the start.
    fn ready(&self) -> bool { std::fs::metadata(self.file()).is_ok_and(|m| m.len() == SYMBOLS.len() as u64) && registered(&entry()).is_some_and(|p| p == self.file()) }
}
fn entry() -> String { format!("{SYMBOLS_FACE} (TrueType)") }
fn registered(name: &str) -> Option<PathBuf> {
    let (mut data, mut len) = ([0u16; 1024], 2048u32);
    // SAFETY: null-terminated names and a buffer with its size in bytes. 2: only text.
    let done = unsafe { RegGetValueW(HKCU, wide(FONTS_KEY).as_ptr(), wide(name).as_ptr(), 2, null_mut(), data.as_mut_ptr().cast(), &mut len) } == 0;
    done.then(|| PathBuf::from(OsString::from_wide(data.split(|c| *c == 0).next().unwrap_or(&[]))))
}
/// Entry in the user's own font list. None removes it.
fn register(name: &str, path: Option<&Path>) -> bool {
    let mut key = null_mut();
    // SAFETY: null-terminated names and a buffer with its exact size in bytes; the key is closed once.
    unsafe {
        if RegCreateKeyExW(HKCU, wide(FONTS_KEY).as_ptr(), 0, null(), 0, 0x2, null(), &mut key, null_mut()) != 0 { return false; }
        let done = match path {
            Some(path) => { let data = wide(path); RegSetValueExW(key, wide(name).as_ptr(), 0, 1, data.as_ptr().cast(), data.len() as u32 * 2) == 0 }
            None => matches!(RegDeleteValueW(key, wide(name).as_ptr()), 0 | 2),
        };
        RegCloseKey(key);
        done
    }
}
fn json(s: &str) -> String { s.chars().flat_map(|c| match c { '"' | '\\' => vec!['\\', c], c if c < ' ' => vec![' '], c => vec![c] }).collect() }
/// The usual font goes first: it gives the letters and the size of the cells.
fn profile(exe: &str) -> String {
    let exe = json(exe);
    format!("{{\"profiles\":[{{\"name\":\"{PROFILE}\",\"commandline\":\"\\\"{exe}\\\" --symbols\",\"icon\":\"{exe}\",\"tabTitle\":\"{PROFILE}\",\"font\":{{\"face\":\"Cascadia Mono, {SYMBOLS_FACE}\"}}}}]}}\n")
}
/// Nothing is touched while a window could be using it.
fn closed() -> Result<(), String> {
    let open = crate::windows::collect().processes.iter().any(|p| p.name.eq_ignore_ascii_case("WindowsTerminal.exe"));
    if open { Err("Close every Windows Terminal window first, and then run this again. Nothing has been changed.".into()) } else { Ok(()) }
}
/// Profile first, so that nothing asks for a font that is going away; then the list, and the file last.
fn forget(setup: &Setup, fonts: &[(&str, &str)]) -> Vec<PathBuf> {
    let mut left = Vec::new();
    for (file, name) in fonts {
        let file = setup.fonts.join(file);
        register(name, None);
        if !file.exists() { continue; }
        unload(&file);
        let _ = std::fs::remove_file(file.with_extension("LICENSE.txt"));
        let _ = std::fs::remove_file(file.with_extension("old"));
        if std::fs::remove_file(&file).is_err() { left.push(file); }
    }
    left
}
fn told(done: &str, left: &[PathBuf]) -> String {
    let rest: String = left.iter().map(|p| format!("\nStill in use, delete it after signing out: {}", p.display())).collect();
    format!("{done}{rest}")
}
/// `taskmon --setup-terminal`: once, asked for by the user, and never from the panel.
pub fn prepare() -> Result<String, String> {
    match terminal() {
        None => return Err("Windows Terminal is not installed. Nothing has been changed.".into()),
        Some(v) if v < TERMINAL => return Err(format!("Windows Terminal {}.{} or later is needed. Nothing has been changed.", TERMINAL.0, TERMINAL.1)),
        _ => closed()?,
    }
    let setup = Setup::new().ok_or("The folder of the user was not found.")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_str().ok_or("The path of this program is not valid text.")?;
    let file = setup.file();
    fn failed(what: &str) -> impl Fn(std::io::Error) -> String + '_ { move |e| format!("{what}: {e}") }
    std::fs::create_dir_all(&setup.fonts).map_err(failed("Could not create the folder of fonts"))?;
    match std::fs::read(&file) {
        Ok(now) if now == SYMBOLS => {}
        Ok(_) => return Err(format!("{} is not the font of this version, and it is never written over. Run --remove-terminal first.", file.display())),
        Err(_) => std::fs::write(&file, SYMBOLS).map_err(failed("Could not write the font"))?,
    }
    // Windows has to be able to open it before anything asks for it.
    let path = wide(&file);
    // SAFETY: null-terminated path; the private load is undone at once, with the same flags.
    let opens = unsafe { let n = AddFontResourceExW(path.as_ptr(), PRIVATE, null()); if n > 0 { RemoveFontResourceExW(path.as_ptr(), PRIVATE, null()); } n > 0 };
    if !opens || !register(&entry(), Some(&file)) { forget(&setup, &[(SYMBOLS_FILE, &entry())]); return Err("Windows did not accept the font. Nothing has been left installed.".into()); }
    let _ = std::fs::write(file.with_extension("LICENSE.txt"), LICENSE);
    unload(&file);
    // SAFETY: the same path. It stays for this session; from the next one on, Windows takes it from its list.
    unsafe { AddFontResourceExW(path.as_ptr(), 0, null()); }
    let folder = setup.profile.parent().ok_or("The folder of profiles was not found.")?;
    std::fs::create_dir_all(folder).map_err(failed("Could not create the folder of profiles"))?;
    // Windows Terminal never sees half a file.
    let half = setup.profile.with_extension("tmp");
    std::fs::write(&half, profile(exe)).and_then(|()| std::fs::rename(&half, &setup.profile)).map_err(failed("Could not write the profile"))?;
    let left = forget(&setup, &OLD);
    Ok(told(&format!("Ready. Open Windows Terminal and choose \"{PROFILE}\" in the menu of its tabs.\nTo undo it: taskmon --remove-terminal"), &left))
}
/// `taskmon --remove-terminal`: leaves nothing of this version or the ones before.
pub fn remove() -> Result<String, String> {
    closed()?;
    let setup = Setup::new().ok_or("The folder of the user was not found.")?;
    if setup.profile.exists() { std::fs::remove_file(&setup.profile).map_err(|e| format!("Could not remove the profile: {e}"))?; }
    if let Some(folder) = setup.profile.parent() { let _ = std::fs::remove_dir(folder); } // only if empty
    let own = entry();
    let left = forget(&setup, &[(SYMBOLS_FILE, own.as_str()), OLD[0], OLD[1]]);
    Ok(told("Removed: the font and the profile of Windows Terminal.", &left))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The names inside a font, in its table `name`.
    fn has_name(font: &[u8], name: &str) -> bool { let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect(); font.windows(name.len()).any(|w| w == name) }
    #[test] fn names_versions_and_profile() {
        assert!(has_name(CONSOLE, CONSOLE_FACE) && has_name(SYMBOLS, SYMBOLS_FACE) && !has_name(SYMBOLS, "Cascadia") && CONSOLE_FACE.len() < 32);
        assert!(SYMBOLS_FILE.contains(SYMBOLS_FACE.rsplit(' ').next().unwrap()));
        assert_eq!((version("Microsoft.WindowsTerminal_1.25.3551.0_x64__8wekyb3d8bbwe"), version("x"), version("a_1")), (Some((1, 25)), None, None));
        let text = profile(r#"C:\a "b"\taskmon.exe"#);
        assert!(text.contains(r#""commandline":"\"C:\\a \"b\"\\taskmon.exe\" --symbols""#) && text.contains(r#""face":"Cascadia Mono, Taskmon Symbols 1""#), "{text}");
    }
    #[test] fn the_drawings_for_the_memory_of_the_window_fit() {
        let data = crate::tui::DRAWINGS.strip_prefix("\x1bP1;0;2;16;1;2;32;1{ @").and_then(|d| d.strip_suffix("\x1b\\")).unwrap();
        let cells: Vec<_> = data.split(';').collect();
        // 24 ways of filling a cell two halves for each icon and an upper half. A line too many, and Windows Terminal ignores them all.
        assert_eq!(cells.len(), 24 + 35 * 2 + 1);
        assert!(cells.iter().all(|c| c.split('/').count() <= 6 && c.split('/').all(|l| l.len() <= 16 && l.bytes().all(|b| (b'?'..=b'~').contains(&b)))));
    }
    #[test] fn windows_can_open_both_fonts() {
        for (i, font) in [CONSOLE, SYMBOLS].into_iter().enumerate() {
            let file = std::env::temp_dir().join(format!("taskmon-test-{}-{i}.ttf", std::process::id()));
            std::fs::write(&file, font).unwrap();
            let path = wide(&file);
            // SAFETY: null-terminated path; the load is only for this process and is undone.
            let n = unsafe { let n = AddFontResourceExW(path.as_ptr(), PRIVATE, null()); RemoveFontResourceExW(path.as_ptr(), PRIVATE, null()); n };
            let _ = std::fs::remove_file(&file);
            assert_eq!(n, 1);
        }
    }
}
