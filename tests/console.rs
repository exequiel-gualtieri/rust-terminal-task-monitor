//! Drives the real program in a real, hidden Windows console: keys, mouse, resizing, settings and Ctrl+C.
//! It is a single test because a process can only be attached to one console at a time.
#![cfg(windows)]
use std::ffi::c_void;
use std::time::{Duration, Instant};
type Handle = *mut c_void;

#[repr(C)] #[derive(Clone, Copy, Default)] struct Coord { x: i16, y: i16 }
#[repr(C)] #[derive(Clone, Copy, Default)] struct Rect { left: i16, top: i16, right: i16, bottom: i16 }
#[repr(C)] #[derive(Clone, Copy, Default)] struct Info { size: Coord, cursor: Coord, attributes: u16, window: Rect, max: Coord }
#[repr(C)] #[derive(Clone, Copy)] struct Key { down: i32, repeat: u16, vk: u16, scan: u16, ch: u16, control: u32 }
#[repr(C)] #[derive(Clone, Copy)] struct Mouse { at: Coord, buttons: u32, control: u32, flags: u32 }
#[repr(C)] union Event { key: Key, mouse: Mouse }
#[repr(C)] struct Record { kind: u16, event: Event }
#[repr(C)] struct Startup { size: u32, reserved: *mut u16, desktop: *mut u16, title: *mut u16, x: u32, y: u32, w: u32, h: u32,
    columns: u32, rows: u32, fill: u32, flags: u32, show: u16, extra: u16, extra_data: *mut u8, input: Handle, output: Handle, error: Handle }
#[repr(C)] struct Process { process: Handle, thread: Handle, pid: u32, tid: u32 }

#[link(name = "kernel32")]
extern "system" {
    fn CreateProcessW(app: *const u16, line: *mut u16, pa: *const c_void, ta: *const c_void, inherit: i32, flags: u32,
        env: *const c_void, dir: *const u16, startup: *const Startup, out: *mut Process) -> i32;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
    fn TerminateProcess(h: Handle, code: u32) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn FreeConsole() -> i32;
    fn AttachConsole(pid: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *const c_void, how: u32, flags: u32, template: Handle) -> Handle;
    fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: Handle, info: *mut Info) -> i32;
    fn SetConsoleWindowInfo(h: Handle, absolute: i32, rect: *const Rect) -> i32;
    fn SetConsoleScreenBufferSize(h: Handle, size: Coord) -> i32;
    fn ReadConsoleOutputCharacterW(h: Handle, text: *mut u16, len: u32, at: Coord, read: *mut u32) -> i32;
    fn WriteConsoleInputW(h: Handle, records: *const Record, len: u32, written: *mut u32) -> i32;
    fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    fn GetStdHandle(which: u32) -> Handle;
    fn SetStdHandle(which: u32, h: Handle) -> i32;
    fn SetConsoleCtrlHandler(handler: *const c_void, add: i32) -> i32;
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

struct Session { process: Process, input: Handle, output: Handle }
impl Session {
    fn start(exe: &std::path::Path) -> Self {
        let mut line = wide(&format!("\"{}\"", exe.display()));
        // SAFETY: plain structures valid when zeroed; every buffer outlives its call.
        unsafe {
            let mut startup: Startup = std::mem::zeroed();
            startup.size = std::mem::size_of::<Startup>() as u32;
            startup.flags = 1; // use `show`, which is zero: a hidden window
            let mut process: Process = std::mem::zeroed();
            // The program must get the handles of its new console, not ours, which may be redirected.
            // They are put back afterwards so the test output is not lost.
            let ours = [-10i32, -11, -12].map(|which| (which as u32, GetStdHandle(which as u32)));
            for (which, _) in ours { SetStdHandle(which, std::ptr::null_mut()); }
            const CREATE_NEW_CONSOLE: u32 = 0x10;
            assert_ne!(CreateProcessW(std::ptr::null(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, CREATE_NEW_CONSOLE,
                std::ptr::null(), std::ptr::null(), &startup, &mut process), 0, "could not start {}", exe.display());
            FreeConsole();
            let limit = Instant::now() + Duration::from_secs(15);
            while AttachConsole(process.pid) == 0 {
                assert!(Instant::now() < limit, "could not attach to the console");
                std::thread::sleep(Duration::from_millis(50));
            }
            for (which, handle) in ours { SetStdHandle(which, handle); }
            let open = |name: &str| CreateFileW(wide(name).as_ptr(), 0xC000_0000, 3, std::ptr::null(), 3, 0, std::ptr::null_mut());
            println!("attached to {}", process.pid);
            Self { process, input: open("CONIN$"), output: open("CONOUT$") }
        }
    }
    fn info(&self) -> Info {
        let mut info = Info::default();
        // SAFETY: live handle and valid output structure.
        assert_ne!(unsafe { GetConsoleScreenBufferInfo(self.output, &mut info) }, 0, "{:?}: {}", self.output, std::io::Error::last_os_error());
        info
    }
    /// Text of each visible row.
    fn rows(&self) -> Vec<String> {
        let window = self.info().window;
        let width = (window.right - window.left + 1) as usize;
        (window.top..=window.bottom).map(|y| {
            let (mut text, mut read) = (vec![0u16; width], 0);
            // SAFETY: the buffer has room for `width` units.
            unsafe { ReadConsoleOutputCharacterW(self.output, text.as_mut_ptr(), width as u32, Coord { x: window.left, y }, &mut read); }
            String::from_utf16_lossy(&text[..read as usize])
        }).collect()
    }
    fn wait(&self, what: &str, test: impl Fn(&[String]) -> bool) -> Vec<String> {
        let limit = Instant::now() + Duration::from_secs(15);
        loop {
            let rows = self.rows();
            if test(&rows) { return rows; }
            assert!(Instant::now() < limit, "timed out: {what}\n{}", rows.join("\n"));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn send(&self, record: Record) {
        let mut written = 0;
        // SAFETY: a single valid record.
        assert_ne!(unsafe { WriteConsoleInputW(self.input, &record, 1, &mut written) }, 0);
    }
    fn key(&self, vk: u16, ch: u16, control: u32) {
        for down in [1, 0] { self.send(Record { kind: 1, event: Event { key: Key { down, repeat: 1, vk, scan: 0, ch, control } } }); }
    }
    fn mouse(&self, x: usize, y: usize, buttons: u32, flags: u32) {
        let window = self.info().window;
        let at = Coord { x: window.left + x as i16, y: window.top + y as i16 };
        self.send(Record { kind: 2, event: Event { mouse: Mouse { at, buttons, control: 0, flags } } });
    }
    fn resize(&self, columns: i16, rows: i16) {
        // SAFETY: live handle; the window shrinks first so the buffer is never smaller than it.
        unsafe {
            SetConsoleWindowInfo(self.output, 1, &Rect { left: 0, top: 0, right: 0, bottom: 0 });
            SetConsoleScreenBufferSize(self.output, Coord { x: columns, y: rows });
            SetConsoleWindowInfo(self.output, 1, &Rect { left: 0, top: 0, right: columns - 1, bottom: rows - 1 });
        }
    }
    fn assert_clean_exit(&self, how: &str) {
        let (mut code, mut mode) = (u32::MAX, 0);
        // SAFETY: live handles and valid outputs. This process keeps the console alive after the program ends.
        unsafe {
            assert_eq!(WaitForSingleObject(self.process.process, 10_000), 0, "{how} did not close the program");
            GetExitCodeProcess(self.process.process, &mut code);
            GetConsoleMode(self.input, &mut mode);
        }
        assert_eq!(code, 0, "{how}: exit code");
        assert_ne!(mode & 1, 0, "{how}: the console input mode was not restored");
    }
}
impl Drop for Session {
    // SAFETY: handles owned by this session.
    fn drop(&mut self) { unsafe { TerminateProcess(self.process.process, 1); for h in [self.process.process, self.process.thread, self.input, self.output] { CloseHandle(h); } FreeConsole(); } }
}
#[repr(C)] struct ProcessEntry {
    size:u32,usage:u32,pid:u32,heap:usize,module:u32,threads:u32,parent:u32,priority:i32,flags:u32,exe:[u16;260]
}
#[link(name="kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags:u32,pid:u32)->Handle;
    fn Process32FirstW(snapshot:Handle,entry:*mut ProcessEntry)->i32;
    fn Process32NextW(snapshot:Handle,entry:*mut ProcessEntry)->i32;
}
fn module_children(pid:u32)->usize{
    let snap=unsafe{CreateToolhelp32Snapshot(2,0)};
    assert_ne!(snap as isize,-1);let mut entry:ProcessEntry=unsafe{std::mem::zeroed()};entry.size=std::mem::size_of::<ProcessEntry>() as u32;
    let mut count=0;let mut ok=unsafe{Process32FirstW(snap,&mut entry)};
    while ok!=0{
        if entry.parent==pid{
            let end=entry.exe.iter().position(|v|*v==0).unwrap_or(entry.exe.len());
            let name=String::from_utf16_lossy(&entry.exe[..end]);
            if name.starts_with("taskmon-module-"){count+=1;}
        }
        ok=unsafe{Process32NextW(snap,&mut entry)};
    }
    unsafe{CloseHandle(snap)};count
}
fn wait_children(pid:u32,want:usize){
    let end=Instant::now()+Duration::from_secs(8);
    while module_children(pid)!=want{assert!(Instant::now()<end,"expected {want} module children");std::thread::sleep(Duration::from_millis(100));}
}
fn header(rows: &[String]) -> Option<(usize, &String)> { rows.iter().enumerate().find(|(_, r)| r.contains("PROCESS (") && r.contains("PID")) }
fn column(row: &str, name: &str) -> usize { row[..row.find(name).unwrap()].chars().count() }
fn first_pid(rows: &[String]) -> Option<u32> {
    let (y, head) = header(rows)?;
    let end = column(head, "PID") + 5;
    rows.get(y + 1)?.chars().take(end).collect::<String>().split_whitespace().last()?.parse().ok()
}

#[test]
fn keys_mouse_resize_settings_and_ctrl_c() {
    // A copy in its own folder, so the settings of whoever runs the test are neither used nor changed.
    let folder = std::env::temp_dir().join(format!("taskmon-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (exe, file) = (folder.join("taskmon.exe"), folder.join("taskmon.ini"));
    std::fs::copy(std::env::var("TASKMON_EXE").unwrap_or_else(|_| env!("CARGO_BIN_EXE_taskmon").into()), &exe).unwrap();
    let saved = |text: &str| std::fs::read_to_string(&file).is_ok_and(|s| s.contains(text));

    let s = Session::start(&exe);
    s.resize(110, 32);
    s.wait("first sample", |r| header(r).is_some_and(|(_, h)| !h.contains("PROCESS (0)")));

    s.key(0x4d, b'm'.into(), 0);
    s.wait("M sorts by RAM", |r| header(r).is_some_and(|(_, h)| h.contains("RAM MiB ▼")));

    // A click on the header sorts, and a second one reverses the order.
    let rows = s.wait("header", |r| header(r).is_some());
    let (y, head) = header(&rows).unwrap();
    let x = column(head, "PID") + 1;
    s.mouse(x, y, 1, 0); s.mouse(x, y, 0, 0);
    let rows = s.wait("a click sorts by PID", |r| header(r).is_some_and(|(_, h)| h.contains("PID ▲")));
    let first = first_pid(&rows).expect("PID of the first row");
    // The wheel scrolls towards higher PIDs.
    s.mouse(x, y + 3, (-120i32 << 16) as u32, 4);
    s.wait("the wheel scrolls", |r| first_pid(r).is_some_and(|p| p > first));

    // Search: letters that are shortcuts are text while typing, and Esc brings the whole list back.
    s.key(0x46, b'f'.into(), 0);
    s.wait("F opens the search", |r| r.last().is_some_and(|l| l.contains("Search:")));
    for ch in b"tasqm" { s.key(u16::from(ch.to_ascii_uppercase()), u16::from(*ch), 0); }
    s.wait("no matches", |r| r.iter().any(|l| l.contains("No process matches")));
    for _ in 0..2 { s.key(0x08, 8, 0); }
    for ch in b"kmon" { s.key(u16::from(ch.to_ascii_uppercase()), u16::from(*ch), 0); }
    s.wait("only the matches", |r| header(r).is_some_and(|(y, h)| !h.contains("(0/") && h.contains('/')
        && r[y + 1].contains("taskmon") && r[y + 1..r.len() - 1].iter().all(|l| l.trim().is_empty() || l.contains("taskmon"))));
    s.key(0x0d, 13, 0);
    s.wait("Enter keeps the search", |r| r.last().is_some_and(|l| l.contains("F taskmon") && l.contains("whole list")));
    s.key(0x1b, 0x1b, 0);
    s.wait("Esc shows the whole list", |r| header(r).is_some_and(|(_, h)| !h.contains('/')));

    for (columns, lines) in [(70, 20), (120, 36)] {
        s.resize(columns, lines);
        let now = s.info().window;
        let (width, height) = ((now.right - now.left + 1) as usize, (now.bottom - now.top + 1) as usize);
        s.wait("the panel follows the new size", |r| r.len() == height && r[0].contains("RUST TERMINAL TASK MONITOR")
            && r[height - 1].contains("move") && header(r).is_some_and(|(_, h)| h.contains("RAM MiB") && h.trim_end().chars().count() + 4 > width));
    }
    assert!(saved("colors = night") && saved("language = en"), "the settings file was not created with the defaults");
    s.key(0x53, b's'.into(), 0);
    s.wait("S opens the settings", |r| r.iter().any(|r| r.contains("SETTINGS")));
    s.key(0x28, 0, 0x100); // down
    s.key(0x27, 0, 0x100); // right
    s.wait("the right arrow changes the colors", |r| r.iter().any(|r| r.contains("Amber")));
    s.wait("the change is saved", |_| saved("colors = amber"));
    s.key(0x1b, 0x1b, 0);
    s.wait("Esc closes the settings", |r| r.iter().all(|r| !r.contains("SETTINGS")));
    s.key(0x53, b's'.into(), 0);
    s.wait("settings reopened", |r| r.iter().any(|r| r.contains("SETTINGS")));
    s.key(0x27, 0, 0x100); // right: first row is Language
    s.wait("settings switch the language", |r| r.iter().any(|r| r.contains("AJUSTES")));
    s.key(0x1b, 0x1b, 0);
    s.wait("Spanish panel", |r| r.iter().any(|r| r.contains("PROCESO (")));
    s.key(0x43, 3, 8);
    s.assert_clean_exit("Ctrl+C as a key");
    drop(s);
    assert!(saved("language = es"), "the last change was not saved on exit");

    let s = Session::start(&exe);
    s.wait("the second start uses the file", |r| r.iter().any(|r| r.contains("PROCESO (")));
    // SAFETY: this process ignores the signal it is about to send to its own console.
    unsafe { SetConsoleCtrlHandler(std::ptr::null(), 1); assert_ne!(GenerateConsoleCtrlEvent(0, 0), 0); }
    s.assert_clean_exit("Ctrl+C as a signal");
    drop(s);
    let _ = std::fs::remove_dir_all(&folder);
    println!("keys, header click, wheel, two sizes, settings file and both kinds of Ctrl+C: ok");
}

/// Genuine loopback downloads with the preview-only fixed origin; no public asset is needed.
#[cfg(feature="module-preview")]
#[test]
fn real_module_download_and_activation() {
    use std::{io::{Read,Write},net::TcpListener,sync::{Arc,atomic::{AtomicUsize,Ordering}},thread};
    let (Ok(exe),Ok(disk),Ok(network))=(std::env::var("TASKMON_EXE"),std::env::var("TASKMON_TEST_DISK"),std::env::var("TASKMON_TEST_NETWORK")) else { eprintln!("Set TASKMON_EXE, TASKMON_TEST_DISK and TASKMON_TEST_NETWORK to the pinned release preview artifacts");return };
    let disk=std::fs::read(disk).unwrap();let network=std::fs::read(network).unwrap();
    let disk_name="taskmon-module-disk-v0.5.0-windows-x64.exe";let net_name="taskmon-module-network-v0.5.0-windows-x64.exe";
    let folder=std::env::temp_dir().join(format!("taskmon-modules-test-{}",std::process::id()));std::fs::create_dir(&folder).unwrap();
    let local=folder.join("taskmon.exe");std::fs::copy(exe,&local).unwrap();
    let listener=TcpListener::bind("127.0.0.1:4399").unwrap();listener.set_nonblocking(true).unwrap();
    let hits=Arc::new(AtomicUsize::new(0));let count=hits.clone();let fixtures=(disk.clone(),network.clone());
    let server=thread::spawn(move||{
        let deadline=Instant::now()+Duration::from_secs(90);
        while count.load(Ordering::Acquire)<2 && Instant::now()<deadline {
            let Ok((mut stream,_))=listener.accept()else{thread::sleep(Duration::from_millis(20));continue};
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();let mut header=Vec::new();let mut b=[0u8;1];
            while header.len()<8192 && !header.ends_with(b"\r\n\r\n"){if stream.read_exact(&mut b).is_err(){break}header.push(b[0]);}
            let line=String::from_utf8_lossy(&header); let first=line.lines().next().unwrap_or("");
            let body=if first.starts_with(&format!("GET /{disk_name} ")){&fixtures.0}else if first.starts_with(&format!("GET /{net_name} ")){&fixtures.1}else{let _=stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");continue};
            count.fetch_add(1,Ordering::AcqRel);write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            for chunk in body.chunks(2048){stream.write_all(chunk).unwrap();stream.flush().unwrap();thread::sleep(Duration::from_millis(18));}
        }
        assert_eq!(count.load(Ordering::Acquire),2);
    });
    let s=Session::start(&local);for _ in 0..10 {s.resize(120,36);let w=s.info().window;if w.right-w.left>=100{break}thread::sleep(Duration::from_millis(100));}s.wait("first sample",|r|header(r).is_some_and(|(_,h)|!h.contains("PROCESS (0)")));
    assert_eq!(hits.load(Ordering::Acquire),0);assert!(!folder.join("modules").exists(),"no downloads without a request");
    let down=||s.key(0x28,0,0x100);let enter=||s.key(0x0d,13,0);let settings=||s.key(0x53,b's'.into(),0);
    settings();s.wait("modules displayed",|r|r.iter().any(|r|r.contains("MODULES"))&&r.iter().any(|r|r.contains("Disk")&&r.contains("Download")));
    for _ in 0..7{down();}enter();s.wait("disk progress",|r|r.iter().any(|r|r.contains("Disk")&&r.contains('[')&&r.contains('%')));
    s.wait("disk installed",|r|r.iter().any(|r|r.contains("Disk")&&r.contains("Activate")));assert_eq!(std::fs::read(folder.join("modules").join(disk_name)).unwrap(),disk);
    enter();s.wait("disk active",|r|r.iter().any(|r|r.contains("Disk")&&r.contains("Deactivate")));
    down();enter();s.wait("network progress",|r|r.iter().any(|r|r.contains("Network")&&r.contains('[')&&r.contains('%')));
    s.wait("network installed",|r|r.iter().any(|r|r.contains("Network")&&r.contains("Activate")));assert_eq!(std::fs::read(folder.join("modules").join(net_name)).unwrap(),network);
    enter();s.wait("network active",|r|r.iter().any(|r|r.contains("Network")&&r.contains("Deactivate")));settings();
    s.wait("real rate strips",|r|r.iter().any(|l|l.contains("DISK")&&l.contains("Read:"))&&r.iter().any(|l|l.contains("NETWORK")&&l.contains("Down:")));
    settings();for _ in 0..7{down();}enter();s.wait("disk stopped",|r|r.iter().any(|r|r.contains("Disk")&&r.contains("Activate")));down();enter();s.wait("network stopped",|r|r.iter().any(|r|r.contains("Network")&&r.contains("Activate")));settings();
    s.wait("both strips hidden",|r|r.iter().all(|l|!l.contains("DISK")&&!l.contains("NETWORK")));
    s.key(0x51,b'q'.into(),0);s.assert_clean_exit("module test quit");drop(s);server.join().unwrap();
    assert!(std::fs::read_to_string(folder.join("taskmon.ini")).unwrap().contains("module_disk = no"));
    assert!(std::fs::read_to_string(folder.join("taskmon.ini")).unwrap().contains("module_network = no"));
    // Folder created solely for this test; the local fixture binaries are reproducible.
    let _=std::fs::remove_dir_all(&folder);
    println!("no startup downloads; both modules streamed, verified, installed, activated, sampled and disabled");
}

/// Explicit network-enabled smoke test of actual signed releases and the new UI.
#[test]
#[ignore = "requires official module catalog network access"]
fn public_module_catalog_download(){
    let exe=std::env::var("TASKMON_EXE").expect("point at production release executable");
    let dir=std::env::temp_dir().join(format!("taskmon-public-test-{}",std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let local=dir.join("taskmon.exe");std::fs::copy(exe,&local).unwrap();
    let s=Session::start(&local);
    for _ in 0..10{s.resize(120,36);let w=s.info().window;if w.right-w.left>=100{break}std::thread::sleep(Duration::from_millis(100));}
    let down=||s.key(0x28,0,0x100);let enter=||s.key(0x0d,13,0);let settings=||s.key(0x53,b's'.into(),0);
    s.wait("first sample",|r|header(r).is_some_and(|(_,h)|!h.contains("PROCESS (0)")));
    assert!(!dir.join("modules").exists());
    s.mouse(3,3,1,0);s.mouse(3,3,0,0);
    s.wait("real CPU logical graphs",|r|r.iter().any(|r|r.contains("CPU | DETAIL"))&&r.iter().any(|r|r.contains("Logical processors"))&&r.iter().any(|r|r.contains("CPU 01")));
    s.key(0x1b,27,0);s.wait("back to processes",|r|header(r).is_some());
    settings();s.wait("module drawer",|r|r.iter().any(|r|r.contains("Disk")&&r.contains("Download"))&&r.iter().any(|r|r.contains("Refresh module list")));
    for _ in 0..9{down();}enter();
    s.wait("verified live catalog",|r|r.iter().any(|r|r.contains("2 verified")&&r.contains("No updates")));
    assert!(!dir.join("modules").exists(),"refresh must not download modules");
    s.key(0x26,0,0x100);s.key(0x26,0,0x100);enter();
    s.wait("public disk auto active",|r|r.iter().any(|r|r.contains("Monitor disk")&&r.contains("On")));
    assert!(dir.join("modules/taskmon-module-disk.exe").is_file());assert!(dir.join("modules/disk.catalog").is_file());
    down();enter();
    s.wait("public network auto active",|r|r.iter().any(|r|r.contains("Monitor network")&&r.contains("On")));
    assert!(dir.join("modules/taskmon-module-network.exe").is_file());assert!(dir.join("modules/network.catalog").is_file());
    settings();s.wait("real samples",|r|r.iter().any(|l|l.contains("DISK")&&l.contains("Read:"))&&r.iter().any(|l|l.contains("NETWORK")&&l.contains("Down:")));
    wait_children(s.process.pid,2);
    s.key(0x20,32,0);wait_children(s.process.pid,0);
    let paused=s.rows();std::thread::sleep(Duration::from_millis(1100));
    let now=s.rows();
    assert_eq!(paused.iter().filter(|l|l.contains("DISK")||l.contains("NETWORK")).collect::<Vec<_>>(),now.iter().filter(|l|l.contains("DISK")||l.contains("NETWORK")).collect::<Vec<_>>());
    s.key(0x20,32,0);wait_children(s.process.pid,2);
    s.wait("samples resume",|r|r.iter().any(|l|l.contains("DISK")&&l.contains("Read:"))&&r.iter().any(|l|l.contains("NETWORK")&&l.contains("Down:")));
    settings();for _ in 0..7{down();}s.key(0x20,32,0);
    s.wait("disk stopped",|r|r.iter().any(|r|r.contains("Monitor disk")&&r.contains("Off")));
    enter();s.wait("disk restarted",|r|r.iter().any(|r|r.contains("Monitor disk")&&r.contains("On")));
    s.key(0x2e,0,0x100);
    s.wait("disk uninstalled",|r|r.iter().any(|r|r.contains("Disk")&&r.contains("Download")));
    assert!(!dir.join("modules/taskmon-module-disk.exe").exists());assert!(!dir.join("modules/disk.catalog").exists());
    s.key(0x26,0,0x100);s.key(0x58,b'x'.into(),0);
    s.wait("network uninstalled",|r|r.iter().any(|r|r.contains("Network")&&r.contains("Download")));
    assert!(!dir.join("modules/taskmon-module-network.exe").exists());assert!(!dir.join("modules/network.catalog").exists());
    s.key(0x51,b'q'.into(),0);s.assert_clean_exit("public module test quit");drop(s);
    println!("Actual CPU graphs, both signed modules auto-activated, toggled and uninstalled. Test sandbox: {}",dir.display());
}
