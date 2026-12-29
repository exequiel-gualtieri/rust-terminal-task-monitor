//! Finds, installs, starts and stops modules, whichever they are. It knows files, processes and the
//! text of src/module_api.rs, but not what any module does. No network until the user asks for it.
use crate::catalog_refresh::{refresh, Found};
use crate::module_api::{greeting, valid_id, Card, Listing, Output, Request, Status, View, MAX_LINE};
use crate::module_catalog::{parse, Entry, MAX_BYTES};
use crate::module_download::{download, sha256_file};
use crate::settings::{Extras, Lang, Units};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{fs::{MetadataExt, OpenOptionsExt}, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const REPARSE: u32 = 0x400;
const SHARE_READ: u32 = 1;
const NO_WINDOW: u32 = 0x0800_0000;
const POLL: Duration = Duration::from_millis(250);
/// Time a module has to introduce itself.
const GREETING: Duration = Duration::from_secs(8);
/// After this long without a word, its data is no longer shown as current.
const SILENCE: Duration = Duration::from_secs(5);
/// Signed modules that are now part of the program. The one of the icons also installed and replaced a font while Windows
/// Terminal had it open, which can close it. It is not needed for anything else: the program knows no module.
const INCLUDED: [&str; 1] = ["icons"];
/// Time a module has to undo what it did.
const GOODBYE: Duration = Duration::from_millis(1000);
const ACTION: Duration = Duration::from_secs(180);
const MAX_MODULES: usize = 64;

fn ordinary_dir(path: &Path) -> bool { fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & REPARSE == 0) }
fn ordinary_file(path: &Path) -> bool { fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.file_attributes() & REPARSE == 0) }
fn exe_path(dir: &Path, id: &str) -> PathBuf { dir.join(format!("taskmon-module-{id}.exe")) }
fn card_path(dir: &Path, id: &str) -> PathBuf { dir.join(format!("{id}.catalog")) }
fn id_of(file: &str) -> Option<&str> {
    let id = file.strip_suffix(".catalog").or_else(|| local_id(file))?;
    valid_id(id).then_some(id)
}
fn local_id(file: &str) -> Option<&str> { file.strip_prefix("taskmon-module-")?.strip_suffix(".exe").filter(|id| valid_id(id)) }
fn ids_in(dir: &Path, id: fn(&str) -> Option<&str>) -> Vec<String> {
    let Ok(files) = fs::read_dir(dir) else { return Vec::new() };
    let mut ids: Vec<String> = files.flatten().filter_map(|f| id(f.file_name().to_str()?).map(str::to_owned)).collect();
    ids.sort_unstable(); ids.dedup(); ids.truncate(MAX_MODULES);
    ids
}
/// The installed module, if its card is authentic and the file is the one it describes.
fn inspect(dir: &Path, id: &str) -> Option<Entry> {
    let (exe, card) = (exe_path(dir, id), card_path(dir, id));
    if !ordinary_dir(dir) || !ordinary_file(&exe) || !ordinary_file(&card) { return None; }
    let mut bytes = Vec::new();
    fs::File::open(card).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    let entry = parse(id, &bytes).ok()?;
    sha256_file(&exe).is_ok_and(|h| h == entry.hash).then_some(entry)
}
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}
/// Downloads next to the final place and replaces the old files only when everything is right.
fn install(dir: &Path, entry: &Entry, progress: impl FnMut(u64, Option<u64>)) -> Result<(), String> {
    if !dir.exists() { fs::create_dir(dir).map_err(|e| e.to_string())?; }
    if !ordinary_dir(dir) { return Err("Invalid module folder".into()); }
    let (exe, card) = (exe_path(dir, &entry.card.id), card_path(dir, &entry.card.id));
    let (new_exe, new_card) = (exe.with_extension("new"), card.with_extension("new"));
    for path in [&new_exe, &new_card] { let _ = fs::remove_file(path); }
    let result = download(&entry.url(), &new_exe, &entry.hash, progress).and_then(|()| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&new_card).map_err(|e| e.to_string())?;
        file.write_all(&entry.bytes).and_then(|()| file.sync_all()).map_err(|e| e.to_string())?;
        drop(file);
        // If it stops between the two, the file does not match its card and is not started.
        fs::rename(&new_exe, &exe).and_then(|()| fs::rename(&new_card, &card)).map_err(|e| e.to_string())
    });
    if result.is_err() { for path in [&new_exe, &new_card] { let _ = fs::remove_file(path); } }
    result
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Voice { Waiting, Heard(Instant), Bad, Ended }
struct Talk { output: Output, voice: Voice, lines: u64 }
/// Reads the output of a module until it ends or breaks the format.
fn listen(id: &str, mut input: impl Read, talk: &Mutex<Talk>) {
    let (mut chunk, mut line, mut hello) = ([0u8; 512], Vec::with_capacity(MAX_LINE), false);
    let end = |voice| if let Ok(mut t) = talk.lock() { t.voice = voice; };
    loop {
        let count = match input.read(&mut chunk) { Ok(0) | Err(_) => return end(Voice::Ended), Ok(n) => n };
        for &byte in &chunk[..count] {
            if byte != b'\n' {
                if line.len() >= MAX_LINE { return end(Voice::Bad); }
                line.push(byte);
                continue;
            }
            let Ok(text) = std::str::from_utf8(&line) else { return end(Voice::Bad) };
            let text = text.trim_end_matches('\r');
            let Ok(mut t) = talk.lock() else { return };
            let right = if hello { t.output.read(text) } else { greeting(text, id) };
            hello = true;
            if !right { t.voice = Voice::Bad; return; }
            t.voice = Voice::Heard(Instant::now());
            t.lines += 1;
            drop(t);
            line.clear();
        }
    }
}
struct Running { child: Child, talk: Arc<Mutex<Talk>>, started: Instant, seen: u64 }
impl Running {
    fn start(id: &str, path: &Path, args: &[String]) -> Option<Self> {
        let mut command = Command::new(path);
        command.args(args).current_dir(path.parent()?).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).env_clear().creation_flags(NO_WINDOW);
        // Windows needs the first two to find its own libraries; the rest only say which terminal this is.
        // Nothing else from the user's environment is passed on.
        for name in ["SystemRoot", "WINDIR", "WT_SESSION", "WT_PROFILE_ID", "TERM_PROGRAM"] { if let Some(value) = std::env::var_os(name) { command.env(name, value); } }
        let mut child = command.spawn().ok()?;
        let talk = Arc::new(Mutex::new(Talk { output: Output::default(), voice: Voice::Waiting, lines: 0 }));
        // From here on, dropping it also ends the process.
        let pipe = child.stdout.take();
        let running = Self { child, talk: Arc::clone(&talk), started: Instant::now(), seen: 0 };
        let (pipe, id) = (pipe?, id.to_owned());
        thread::Builder::new().name("module-output".into()).spawn(move || listen(&id, pipe, &talk)).ok()?;
        Some(running)
    }
    /// What is new since the last call, and how it is doing.
    fn news(&mut self) -> (Option<Output>, Voice) {
        let Ok(t) = self.talk.lock() else { return (None, Voice::Bad) };
        // Just started, it is still introducing itself: its rows would come and go if they were shown one by one.
        let settling = matches!(t.voice, Voice::Heard(at) if at.elapsed() < Duration::from_millis(50)) && self.started.elapsed() < Duration::from_secs(2);
        let output = (t.lines != self.seen && !settling).then(|| t.output.clone());
        if output.is_some() { self.seen = t.lines; }
        (output, t.voice)
    }
}
impl Drop for Running {
    /// Closing its input is the signal to end, so a module can undo what it did. If it takes long, it is ended.
    /// Windows closes it too if this program disappears.
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let limit = Instant::now() + GOODBYE;
        while Instant::now() < limit {
            if self.child.try_wait().is_ok_and(|s| s.is_some()) { return; }
            thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum Job { Working(Status), Done(bool) }
struct Slot {
    card: Card,
    path: PathBuf,
    local: bool,
    /// SHA-256 of the installed file, from its signed card.
    hash: Option<String>,
    listed: Option<Entry>,
    status: Status,
    /// It should be running: also while paused, updating or doing an action.
    wanted: bool,
    output: Output,
    /// Chosen settings.
    options: BTreeMap<String, String>,
    /// Result of the last action. It stays until the next one.
    note: String,
    job: Option<Arc<Mutex<Job>>>,
    running: Option<Running>,
    action: Option<Running>,
}
impl Slot {
    fn new(card: Card, path: PathBuf, status: Status) -> Self {
        Self { card, path, local: false, hash: None, listed: None, status, wanted: false, output: Output::default(), options: BTreeMap::new(), note: String::new(), job: None, running: None, action: None }
    }
    fn installed(dir: &Path, id: &str) -> Self {
        let mut slot = Self::new(Card::unknown(id), exe_path(dir, id), Status::Invalid);
        slot.inspect(dir);
        slot
    }
    fn inspect(&mut self, dir: &Path) {
        match inspect(dir, &self.card.id) {
            Some(entry) => { self.card = entry.card; self.hash = Some(entry.hash); self.status = Status::Off; }
            None => { self.hash = None; self.status = if self.path.exists() || card_path(dir, &self.card.id).exists() { Status::Invalid } else { Status::Failed }; }
        }
    }
    fn update(&self) -> Option<&Entry> { self.listed.as_ref().filter(|e| self.hash.is_some() && !self.local && newer(&e.card.version, &self.card.version)) }
    fn ready(&self) -> bool { matches!(self.status, Status::Off | Status::On) }
    fn view(&self) -> View {
        let (mut card, mut output) = (self.card.clone(), self.output.clone());
        // The signed card wins. A local module introduces itself.
        if self.local { if let Some(name) = output.name.take() { card.name = name; } if let Some(about) = output.about.take() { card.about = about; } }
        if !self.note.is_empty() { output.note.clone_from(&self.note); }
        let chosen = output.options.iter().map(|o| self.options.get(&o.key).and_then(|v| o.values.iter().position(|x| x.0 == *v)).unwrap_or(0)).collect();
        View { chosen, card, status: self.status, local: self.local, update: self.update().map(|e| e.card.version.clone()), output }
    }
    /// `what`: "run", "off" or "do" and an action. The rest is the same for all.
    fn launch(&mut self, what: &[&str], context: &[String; 8]) -> Option<Running> {
        if !ordinary_file(&self.path) { self.status = Status::Invalid; return None; }
        // Nobody can change the file between the check and the start.
        let _guard = OpenOptions::new().read(true).share_mode(SHARE_READ).open(&self.path).ok()?;
        if !self.local && !self.hash.as_ref().is_some_and(|h| sha256_file(&self.path).is_ok_and(|x| x == *h)) { self.status = Status::Invalid; return None; }
        let mut args: Vec<String> = what.iter().map(|s| s.to_string()).chain(context.iter().cloned()).collect();
        for (key, value) in &self.options { args.extend(["--option".into(), format!("{key}={value}")]); }
        Running::start(&self.card.id, &self.path, &args)
    }
    fn included(&self) -> bool { !self.local && INCLUDED.contains(&self.card.id.as_str()) }
    fn start(&mut self, context: &[String; 8]) {
        self.running = None; // the previous one ends before the new one starts
        if self.included() {
            self.status = Status::Failed;
            self.note = say(context, "Now part of dotop: remove it", "Ya viene en dotop: quítalo");
            return;
        }
        self.running = self.launch(&["run"], context);
        if self.running.is_some() { self.status = Status::On; } else if self.status != Status::Invalid { self.status = Status::Failed; }
    }
    fn stop(&mut self) {
        (self.running, self.action, self.wanted) = (None, None, false);
        self.output = Output { name: self.output.name.take(), about: self.output.about.take(), ..Output::default() };
        self.note.clear();
        if self.ready() { self.status = Status::Off; }
    }
    fn install(&mut self, dir: &Path) -> bool {
        let Some(entry) = self.listed.clone() else { return false };
        (self.running, self.action) = (None, None);
        self.status = Status::Downloading { received: 0, total: None };
        let job = Arc::new(Mutex::new(Job::Working(self.status)));
        let (writer, dir) = (Arc::clone(&job), dir.to_path_buf());
        let started = thread::Builder::new().name("module-download".into()).spawn(move || {
            let tell = |j| if let Ok(mut slot) = writer.lock() { *slot = j; };
            let result = install(&dir, &entry, |received, total| tell(Job::Working(if total.is_some_and(|t| received >= t) { Status::Installing } else { Status::Downloading { received, total } })));
            tell(Job::Done(result.is_ok()));
        });
        if started.is_ok() { self.job = Some(job); } else { self.status = Status::Failed; }
        true
    }
    /// True if something the panel shows has changed.
    fn poll(&mut self, dir: &Path, now: Instant, paused: bool, context: &[String; 8]) -> bool {
        if let Some(job) = self.job.clone() {
            let Ok(state) = job.lock() else { return false };
            match *state {
                Job::Working(status) => { let changed = self.status != status; self.status = status; return changed; }
                Job::Done(right) => {
                    self.job = None;
                    self.inspect(dir);
                    if !right { self.note = if self.status == Status::Off { say(context, "Update failed", "No se pudo actualizar") } else { say(context, "Download failed", "No se pudo descargar") }; }
                    if self.wanted && self.status == Status::Off { if paused { self.status = Status::On; } else { self.start(context); } }
                    return true;
                }
            }
        }
        if let Some(action) = &mut self.action {
            let (output, voice) = action.news();
            let mut changed = false;
            if let Some(o) = output { if !o.note.is_empty() { self.note = o.note; changed = true; } }
            let late = now.saturating_duration_since(action.started) > ACTION;
            if late || matches!(voice, Voice::Ended | Voice::Bad) {
                self.action = None;
                if late || voice == Voice::Bad { self.note = say(context, "It did not work", "No ha funcionado"); }
                // It starts again to notice what the action has changed.
                if self.wanted && !paused { self.start(context); }
                return true;
            }
            return changed;
        }
        let Some(running) = &mut self.running else { return false };
        let (output, voice) = running.news();
        let mut changed = output.is_some();
        if let Some(output) = output { self.output = output; }
        match voice {
            Voice::Ended if self.output.keep => { self.running = None; }
            Voice::Ended | Voice::Bad => { self.fail(); changed = true; }
            Voice::Waiting if now.saturating_duration_since(running.started) > GREETING => { self.fail(); changed = true; }
            Voice::Heard(at) if !self.output.keep && now.saturating_duration_since(at) > SILENCE => {
                for d in self.output.data.iter_mut().flatten() { if d.value != "--" { d.value = "--".into(); d.level = None; changed = true; } }
                for g in self.output.graphs.iter_mut().flatten() { if g.value != "--" { g.value = "--".into(); g.level = 0.0; changed = true; } }
            }
            _ => {}
        }
        changed
    }
    /// Lets it undo what outlives this program, if it said it would need to.
    fn off(&mut self, context: &[String; 8]) {
        let undo = self.output.undo;
        self.stop();
        if undo { self.action = self.launch(&["off"], context); }
    }
    fn fail(&mut self) { self.stop(); self.status = Status::Failed; }
}

pub struct Host {
    slots: Vec<Slot>,
    dir: PathBuf,
    next_poll: Instant,
    paused: bool,
    /// Words given to every module: language of the panel and process that shows it.
    context: [String; 8],
    /// What dotop.ini says of the installed modules that a local one hides in this run.
    hidden: Extras,
    pub listing: Listing,
    listing_job: Option<Arc<Mutex<Option<Result<Found, String>>>>>,
    changed: bool,
}
impl Host {
    /// `local`: folder of unsigned modules, only for trying them out.
    pub fn new(extras: &Extras, lang: Lang, units: Units, local: Option<&Path>) -> Self {
        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.join("modules"))).unwrap_or_default();
        let mut slots = Vec::new();
        for id in local.map(|l| ids_in(l, local_id)).unwrap_or_default() {
            let mut slot = Slot::new(Card::unknown(&id), exe_path(local.unwrap(), &id), Status::Off);
            (slot.local, slot.wanted) = (true, true);
            slots.push(slot);
        }
        if ordinary_dir(&dir) {
            for id in ids_in(&dir, id_of) {
                if slots.iter().any(|s: &Slot| s.card.id == id) { continue; }
                let mut slot = Slot::installed(&dir, &id);
                slot.wanted = extras.on.contains(&id);
                slot.options = extras.options.iter().filter(|((module, _), _)| *module == id).map(|((_, key), value)| (key.clone(), value.clone())).collect();
                slots.push(slot);
            }
        }
        let is_local = |id: &str| slots.iter().any(|s: &Slot| s.local && s.card.id == id);
        let hidden = Extras { on: extras.on.iter().filter(|id| is_local(id)).cloned().collect(),
            options: extras.options.iter().filter(|((id, _), _)| is_local(id)).map(|(k, v)| (k.clone(), v.clone())).collect(), ..Extras::default() };
        let context = ["--lang".into(), code(lang).into(), "--host".into(), std::process::id().to_string(), "--units".into(), units.code().into(), "--dotop".into(), env!("CARGO_PKG_VERSION").into()];
        let mut host = Self { slots, dir, next_poll: Instant::now(), paused: false, context, hidden, listing: Listing::Idle, listing_job: None, changed: true };
        for slot in &mut host.slots { if slot.wanted && slot.status == Status::Off { slot.start(&host.context); } }
        host
    }
    /// Modules to start next time. Local ones are only for this run.
    pub fn on(&self) -> Vec<String> {
        let mut ids: Vec<_> = self.slots.iter().filter(|s| s.wanted && !s.local).map(|s| s.card.id.clone()).chain(self.hidden.on.iter().cloned()).collect();
        ids.sort_unstable();
        ids
    }
    /// Settings to keep, also only of the installed ones.
    pub fn options(&self) -> BTreeMap<(String, String), String> {
        self.slots.iter().filter(|s| !s.local).flat_map(|s| s.options.iter().map(|(k, v)| ((s.card.id.clone(), k.clone()), v.clone())))
            .chain(self.hidden.options.iter().map(|(k, v)| (k.clone(), v.clone()))).collect()
    }
    /// The modules, if anything has changed since the last call.
    pub fn views(&mut self) -> Option<Vec<View>> { std::mem::take(&mut self.changed).then(|| self.slots.iter().map(Slot::view).collect()) }
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused { return; }
        self.paused = paused;
        for slot in &mut self.slots {
            // What it last said stays on screen. One that has said everything is not measuring: there is nothing to stop.
            if slot.output.keep && slot.running.is_some() { continue; }
            if paused { slot.running = None; } else if slot.wanted && slot.action.is_none() && slot.ready() { slot.start(&self.context); }
        }
        self.changed = true;
    }
    /// What every module is told. When it changes, they start again.
    pub fn set_context(&mut self, lang: Lang, units: Units) {
        if self.context[1] == code(lang) && self.context[5] == units.code() { return; }
        (self.context[1], self.context[5]) = (code(lang).into(), units.code().into());
        if !self.paused { for slot in &mut self.slots { if slot.wanted && slot.action.is_none() && slot.ready() { slot.start(&self.context); } } }
        self.changed = true;
    }
    pub fn request(&mut self, request: Request) {
        self.changed = true;
        let id = match &request {
            Request::List => return self.ask_for_list(),
            Request::Toggle(id) | Request::Update(id) | Request::Remove(id) | Request::Act(id, _) | Request::Set(id, ..) => id,
        };
        let Some(i) = self.slots.iter().position(|s| s.card.id == *id) else { return };
        let slot = &mut self.slots[i];
        if slot.job.is_some() { return; }
        match request {
            Request::Toggle(_) => match slot.status {
                Status::On => slot.off(&self.context),
                // Still undoing the last time: it starts when that ends.
                Status::Off if slot.action.is_some() => { slot.wanted = true; }
                Status::Off => { slot.wanted = true; if self.paused { slot.status = Status::On; } else { slot.start(&self.context); } }
                Status::Failed if slot.local || slot.hash.is_some() => { slot.wanted = true; slot.start(&self.context); }
                // Without a card there is nothing to download yet.
                _ => { slot.wanted = true; if !slot.install(&self.dir) { self.ask_for_list(); } }
            },
            Request::Update(_) => if slot.update().is_some() { slot.install(&self.dir); },
            Request::Remove(_) => if !slot.local && self.remove(i) { self.forget_unlisted(); },
            Request::Act(_, key) => if slot.status == Status::On && slot.action.is_none() && slot.output.actions.iter().any(|a| a.key == key) {
                slot.running = None;
                slot.note = "...".into();
                slot.action = slot.launch(&["do", &key], &self.context);
                if slot.action.is_none() { slot.note = say(&self.context, "It did not work", "No ha funcionado"); slot.start(&self.context); }
            },
            // Only values that the module itself offers.
            Request::Set(_, key, value) => if slot.output.options.iter().any(|o| o.key == key && o.values.iter().any(|v| v.0 == value)) {
                slot.options.insert(key, value);
                if slot.wanted && slot.action.is_none() && !self.paused { slot.start(&self.context); }
            },
            Request::List => {}
        }
    }
    fn remove(&mut self, i: usize) -> bool {
        let slot = &mut self.slots[i];
        let files = [exe_path(&self.dir, &slot.card.id), card_path(&self.dir, &slot.card.id)];
        // Only plain files inside the folder of the program.
        if !ordinary_dir(&self.dir) || files.iter().any(|f| fs::symlink_metadata(f).is_ok() && !ordinary_file(f)) { return false; }
        slot.off(&self.context);
        // The file cannot be deleted while it is running.
        let limit = Instant::now() + Duration::from_secs(5);
        while slot.action.as_mut().is_some_and(|a| a.child.try_wait().is_ok_and(|s| s.is_none())) && Instant::now() < limit { thread::sleep(Duration::from_millis(20)); }
        slot.stop();
        for file in files {
            if fs::remove_file(&file).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) { slot.hash = None; slot.status = Status::Invalid; return true; }
        }
        (slot.hash, slot.status) = (None, Status::Available);
        slot.options.clear();
        if let Some(entry) = &slot.listed { slot.card = entry.card.clone(); }
        true
    }
    fn forget_unlisted(&mut self) { self.slots.retain(|s| s.status != Status::Available || s.listed.is_some()); }
    fn ask_for_list(&mut self) {
        if self.listing_job.is_some() { return; }
        let job = Arc::new(Mutex::new(None));
        let writer = Arc::clone(&job);
        self.listing = Listing::Checking;
        let started = thread::Builder::new().name("module-list".into()).spawn(move || { let r = refresh(); if let Ok(mut slot) = writer.lock() { *slot = Some(r); } });
        if started.is_ok() { self.listing_job = Some(job); } else { self.listing = Listing::Failed; }
    }
    fn listed(&mut self, found: Found) {
        for slot in &mut self.slots { slot.listed = None; }
        for entry in found.entries.into_iter().filter(|e| !INCLUDED.contains(&e.card.id.as_str())) {
            match self.slots.iter_mut().find(|s| s.card.id == entry.card.id) {
                Some(slot) => {
                    if slot.hash.is_none() && !slot.local { slot.card = entry.card.clone(); }
                    slot.listed = Some(entry);
                }
                None => if self.slots.len() < MAX_MODULES {
                    let mut slot = Slot::new(entry.card.clone(), exe_path(&self.dir, &entry.card.id), Status::Available);
                    slot.listed = Some(entry);
                    self.slots.push(slot);
                }
            }
        }
        self.forget_unlisted();
        self.listing = Listing::Ready { rejected: found.rejected };
    }
    pub fn poll(&mut self, now: Instant) {
        if now < self.next_poll { return; }
        self.next_poll = now + POLL;
        if let Some(result) = self.listing_job.as_ref().and_then(|job| job.try_lock().ok()?.take()) {
            self.listing_job = None;
            self.changed = true;
            match result { Ok(found) => self.listed(found), Err(_) => self.listing = Listing::Failed }
        }
        for slot in &mut self.slots { if slot.poll(&self.dir, now, self.paused, &self.context) { self.changed = true; } }
    }
}
fn say(context: &[String; 8], en: &str, es: &str) -> String { if context[1] == "es" { es } else { en }.into() }
fn code(lang: Lang) -> &'static str { if lang == Lang::En { "en" } else { "es" } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module_catalog::tests::{parse_test, CLOCK, CLOCK_NEXT};
    fn heard(bytes: &[u8]) -> Talk {
        let talk = Mutex::new(Talk { output: Output::default(), voice: Voice::Waiting, lines: 0 });
        listen("clock", bytes, &talk);
        talk.into_inner().unwrap()
    }
    #[test] fn a_module_must_introduce_itself_and_respect_the_limits() {
        let good = heard(b"TASKMON/2 clock\r\ndata 0 Time|10:00\nkeep\n");
        assert!(good.voice == Voice::Ended && good.output.keep && good.output.data.len() == 1);
        for bad in [&b"data 0 a|b\n"[..], b"TASKMON/2 other\n", b"TASKMON/1 clock\n", b"TASKMON/2 clock\ndata nine\n", b"TASKMON/2 clock\n\xff\n", &[b'x'; MAX_LINE + 1]] {
            assert_eq!(heard(bad).voice, Voice::Bad);
        }
    }
    #[test] fn a_module_that_is_now_included_is_not_started() {
        let mut slot = Slot::new(Card::unknown("icons"), PathBuf::new(), Status::Off);
        slot.hash = Some("0".into());
        slot.start(&Default::default());
        assert!(slot.status == Status::Failed && slot.note.contains("remove") && slot.running.is_none());
        slot.local = true; assert!(!slot.included());
    }
    #[test] fn trying_local_modules_does_not_forget_the_installed_ones() {
        let folder = std::env::temp_dir().join(format!("dotop-local-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("taskmon-module-disk.exe"), b"not a program").unwrap();
        let extras = Extras { on: vec!["disk".into()], options: [(("disk".into(), "unit".into()), "bits".into())].into(), ..Extras::default() };
        let mut host = Host::new(&extras, Lang::En, Units::Bytes, Some(&folder));
        host.request(Request::Toggle("disk".into()));
        assert_eq!((host.on(), host.options()), (extras.on, extras.options));
        let _ = fs::remove_dir_all(&folder);
    }
    #[test] fn versions_compare_as_numbers() { assert!(newer("1.10.0", "1.9.9") && !newer("1.0.0", "1.0.0") && !newer("1.0.0", "2.0.0")); }
    #[test] fn the_list_decides_which_modules_there_are() {
        let mut host = Host { slots: Vec::new(), dir: PathBuf::from("none"), next_poll: Instant::now(), paused: false, context: Default::default(), hidden: Extras::default(), listing: Listing::Idle, listing_job: None, changed: false };
        let found = |bytes: &[u8]| Found { entries: vec![parse_test("clock", bytes).unwrap()], rejected: 1 };
        host.listed(found(CLOCK));
        assert_eq!((host.slots.len(), host.slots[0].status, host.listing), (1, Status::Available, Listing::Ready { rejected: 1 }));
        // Installed: the newer version is offered, and the card shown is still the installed one.
        host.slots[0].hash = Some("a".repeat(64)); host.slots[0].status = Status::Off;
        host.listed(found(CLOCK_NEXT));
        assert_eq!((host.slots[0].view().update.as_deref(), host.slots[0].card.version.as_str()), (Some("1.10.0"), "1.0.0"));
        // No longer in the list: an installed module stays, an available one goes.
        host.listed(Found { entries: vec![], rejected: 0 });
        assert!(host.slots.len() == 1 && host.slots[0].update().is_none());
        host.slots[0].hash = None; host.slots[0].status = Status::Available;
        host.listed(Found { entries: vec![], rejected: 0 });
        assert!(host.slots.is_empty());
    }
    #[test] fn only_module_names_are_taken_from_a_folder() {
        assert_eq!((id_of("disk.catalog"), id_of("taskmon-module-my-font.exe"), local_id("taskmon-module-a.exe")), (Some("disk"), Some("my-font"), Some("a")));
        for bad in ["dotop.exe", "disk.new", "Disk.catalog", "taskmon-module-.exe", "taskmon-module-A.exe"] { assert!(id_of(bad).is_none()); }
        assert!(local_id("disk.catalog").is_none());
    }
}
