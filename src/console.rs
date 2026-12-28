//! Windows console: VT mode, size, keyboard, mouse and output. Restores everything on exit.
use crate::tui::Input;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
type Handle = *mut c_void;

#[repr(C)] #[derive(Clone, Copy, Default)] struct Coord { x: i16, y: i16 }
#[repr(C)] #[derive(Clone, Copy, Default)] struct SmallRect { left: i16, top: i16, right: i16, bottom: i16 }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct ScreenInfo { size: Coord, cursor: Coord, attributes: u16, window: SmallRect, max: Coord }
#[repr(C)] #[derive(Clone, Copy)]
struct KeyEvent { down: i32, repeat: u16, vk: u16, scan: u16, ch: u16, control: u32 }
#[repr(C)] #[derive(Clone, Copy)]
struct MouseEvent { at: Coord, buttons: u32, control: u32, flags: u32 }
#[repr(C)] union Event { key: KeyEvent, mouse: MouseEvent }
#[repr(C)] struct InputRecord { kind: u16, event: Event }
#[repr(C)] struct FontInfo { size: u32, index: u32, cell: Coord, family: u32, weight: u32, face: [u16; 32] }
const _: () = assert!(std::mem::size_of::<FontInfo>() == 84 && std::mem::size_of::<InputRecord>() == 20 && std::mem::size_of::<ScreenInfo>() == 22);

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(which: u32) -> Handle;
    fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
    fn SetConsoleMode(h: Handle, mode: u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: Handle, info: *mut ScreenInfo) -> i32;
    fn PeekConsoleInputW(h: Handle, records: *mut InputRecord, len: u32, read: *mut u32) -> i32;
    fn ReadConsoleInputW(h: Handle, records: *mut InputRecord, len: u32, read: *mut u32) -> i32;
    fn GetCurrentConsoleFontEx(h: Handle, maximized: i32, info: *mut FontInfo) -> i32;
    fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    fn WriteConsoleW(h: Handle, text: *const u16, len: u32, written: *mut u32, reserved: *mut c_void) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn CreateFontW(h: i32, w: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32,
        charset: u32, out_precision: u32, clip_precision: u32, quality: u32, pitch: u32, face: *const u16) -> Handle;
    fn GetGlyphIndicesW(dc: Handle, text: *const u16, count: i32, glyphs: *mut u16, flags: u32) -> u32;
}

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
/// Ctrl+C and Ctrl+Break ask for an orderly exit; closing the window follows its normal course.
unsafe extern "system" fn on_signal(kind: u32) -> i32 {
    if kind > 1 { return 0; }
    INTERRUPTED.store(true, Ordering::Release);
    1
}

pub struct Console { input: Handle, output: Handle, old_in: u32, old_out: u32, wheel: i32, buttons: u32, utf16:Vec<u16> }
impl Console {
    /// None if the input or output is not a console with VT support.
    pub fn open() -> Option<Self> {
        // SAFETY: standard handles of the process; the pointers are valid local variables.
        unsafe {
            let (input, output) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
            let (mut old_in, mut old_out) = (0, 0);
            if GetConsoleMode(input, &mut old_in) == 0 || GetConsoleMode(output, &mut old_out) == 0 { return None; }
            // PROCESSED_OUTPUT | VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN, without automatic wrapping.
            if SetConsoleMode(output, 0x1 | 0x4 | 0x8) == 0 { return None; }
            // WINDOW_INPUT | MOUSE_INPUT | EXTENDED_FLAGS: no quick edit, which freezes the output on click.
            if SetConsoleMode(input, 0x8 | 0x10 | 0x80) == 0 { SetConsoleMode(output, old_out); return None; }
            SetConsoleCtrlHandler(Some(on_signal), 1);
            let mut console = Self { input, output, old_in, old_out, wheel: 0, buttons: 0, utf16:Vec::new() };
            console.write("\x1b[?1049h\x1b[?25l\x1b[2J");
            Some(console)
        }
    }
    /// The classic console only draws what its font has; modern terminals look for the character in others.
    pub fn has_braille(&self) -> bool {
        // SAFETY: local buffers of the stated size; the GDI objects created here are released here.
        unsafe {
            if !crate::font::classic() { return true; }
            let mut font: FontInfo = std::mem::zeroed();
            font.size = std::mem::size_of::<FontInfo>() as u32;
            if GetCurrentConsoleFontEx(self.output, 0, &mut font) == 0 { return false; }
            font.face[31] = 0;
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() { return false; }
            let handle = CreateFontW(16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, font.face.as_ptr());
            let old = SelectObject(dc, handle);
            let (text, mut glyph) = ([0x28ffu16], [0xffffu16]);
            let count = GetGlyphIndicesW(dc, text.as_ptr(), 1, glyph.as_mut_ptr(), 1); // 1: marks missing glyphs with 0xffff
            SelectObject(dc, old);
            DeleteObject(handle);
            DeleteDC(dc);
            count == 1 && glyph[0] != 0xffff
        }
    }
    /// Whether the window takes downloadable characters: it says so, with a 7, when asked for its attributes. The answer
    /// comes as if it had been typed, so it is read whole here.
    pub fn keeps_drawings(&mut self) -> bool {
        if !self.write("\x1b[c") { return false; }
        let (start, mut answer) = (std::time::Instant::now(), String::new());
        while start.elapsed() < std::time::Duration::from_millis(150) && !answer.ends_with('c') {
            // SAFETY: reads only after confirming there are events; `kind` says which field is valid.
            unsafe {
                let mut record: InputRecord = std::mem::zeroed();
                let (mut pending, mut read) = (0, 0);
                if PeekConsoleInputW(self.input, &mut record, 1, &mut pending) == 0 || pending == 0 { std::thread::sleep(std::time::Duration::from_millis(1)); continue; }
                if ReadConsoleInputW(self.input, &mut record, 1, &mut read) == 0 { return false; }
                if record.kind == 1 && record.event.key.down != 0 && record.event.key.ch != 0 { answer.extend(char::from_u32(record.event.key.ch.into())); }
            }
        }
        attributes(&answer).is_some_and(|mut all| all.any(|n| n == "7"))
    }
    pub fn size(&self) -> (usize, usize) {
        let mut info = ScreenInfo::default();
        // SAFETY: the output structure is valid during the call.
        if unsafe { GetConsoleScreenBufferInfo(self.output, &mut info) } == 0 { return (80, 25); }
        let w = i32::from(info.window.right) - i32::from(info.window.left) + 1;
        let h = i32::from(info.window.bottom) - i32::from(info.window.top) + 1;
        (w.clamp(1, 1000) as usize, h.clamp(1, 500) as usize)
    }
    pub fn write(&mut self, text: &str) -> bool {
        if text.is_empty(){return true}
        self.utf16.clear();self.utf16.extend(text.encode_utf16());
        let mut rest=&self.utf16[..];
        while !rest.is_empty() {
            let (n, mut done) = (rest.len().min(16_000), 0);
            // SAFETY: `n` never exceeds the length of the buffer, which is alive during the call.
            if unsafe { WriteConsoleW(self.output, rest.as_ptr(), n as u32, &mut done, std::ptr::null_mut()) } == 0 || done == 0 { return false; }
            rest = &rest[(done as usize).min(n)..];
        }
        true
    }
    pub fn read(&mut self,out:&mut Vec<Input>)->bool {
        if INTERRUPTED.load(Ordering::Acquire){out.push(Input::Quit);return false}
        let mut resized=false;
        // SAFETY: reads only after confirming there are events, so it never blocks; `kind` says which field is valid.
        unsafe {
            let mut record: InputRecord = std::mem::zeroed();
            let (mut pending, mut read) = (0, 0);
            while PeekConsoleInputW(self.input, &mut record, 1, &mut pending) != 0 && pending > 0 {
                if ReadConsoleInputW(self.input, &mut record, 1, &mut read)==0||read==0{return resized}
                match record.kind {
                    1 if record.event.key.down != 0 => {
                        let key = record.event.key;
                        if let Some(i) = translate(key.vk, key.ch, key.control) { for _ in 0..key.repeat.clamp(1, 20) { out.push(i); if matches!(i, Input::Char(_)) { break; } } }
                    }
                    2 => {
                        let m = record.event.mouse;
                        if m.flags & 4 != 0 {
                            // Touchpads send fractions of 120: they are added up.
                            self.wheel += i32::from((m.buttons >> 16) as i16);
                            let steps = self.wheel / 120;
                            self.wheel -= steps * 120;
                            if steps != 0 { out.push(Input::Wheel(-steps)); }
                        } else {
                            let pressed = m.buttons & 1 != 0 && self.buttons & 1 == 0;
                            self.buttons = m.buttons;
                            if pressed{
                                let mut info=ScreenInfo::default();GetConsoleScreenBufferInfo(self.output,&mut info);
                                let (x,y)=(m.at.x-info.window.left,m.at.y-info.window.top);
                                if x>=0&&y>=0{out.push(Input::Click(x as usize,y as usize));}
                            }
                        }
                    }
                    4=>resized=true,
                    _=>{}
                }
            }
        }
        resized
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        self.write("\x1b[0m\x1b[?25h\x1b[?1049l");
        // SAFETY: same handles and modes read when opening.
        unsafe { SetConsoleCtrlHandler(Some(on_signal), 0); SetConsoleMode(self.output, self.old_out); SetConsoleMode(self.input, self.old_in); }
    }
}
/// "ESC [ ? 61 ; 6 ; 7 c": the first one is the kind of terminal, and the rest what it can do.
fn attributes(answer: &str) -> Option<impl Iterator<Item = &str>> { Some(answer.rsplit_once("\x1b[?")?.1.strip_suffix('c')?.split(';').skip(1)) }
fn translate(vk: u16, ch: u16, control: u32) -> Option<Input> {
    Some(match vk {
        0x26 => Input::Up, 0x28 => Input::Down, 0x21 => Input::PageUp, 0x22 => Input::PageDown,
        0x24 => Input::Home, 0x23 => Input::End, 0x25 => Input::Left, 0x27 => Input::Right, 0x0d => Input::Enter, 0x1b => Input::Escape, 0x2e => Input::Delete, 0x08 => Input::Backspace,
        0x43 if control & 0xc != 0 => Input::Quit, // Ctrl+C arrives as a key so the console can be restored
        _ if ch >= 32 => Input::Char(char::from_u32(u32::from(ch))?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test] fn the_window_says_if_it_keeps_drawings() {
        let has = |answer: &str| super::attributes(answer).is_some_and(|mut all| all.any(|n| n == "7"));
        assert!(has("\x1b[?61;4;6;7;14;21c") && has("x\x1b[?61;6;7c") && !has("\x1b[?1;0c") && !has("\x1b[?7;0c") && !has("\x1b[?61;6;17c") && !has("") && !has("\x1b[?61;7"));
    }
}
